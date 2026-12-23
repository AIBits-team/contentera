//! Login, refresh-token rotation, API tokens, bearer verification, password
//! changes and bootstrap. See the crate README for the token lifecycle.

use chrono::{DateTime, Utc};
use contentera_connect::{
    Session,
    accounts::{NewRefreshToken, NewTokenRow, NewUserRow, SignInRow, TokenOf, TokenState},
};
use uuid::Uuid;

use crate::{
    accountability::Accountability,
    error::{AuthError, Result},
    models::{
        ADMIN_ROLE_NAME, ApiTokenInfo, BootstrapOutcome, CreatedApiToken, NewUser, TokenPair, User,
        UserStatus,
    },
    password::{normalize_email, validate_password},
    secret::SecretString,
    service::{AuthService, stored_user},
    session::{RefreshDecision, RefreshState, evaluate_refresh},
    tokens::{
        api_token_display_prefix, generate_api_token, generate_refresh_token, hash_token,
        hashes_equal, is_agent_token, is_api_token, is_refresh_token,
    },
};

/// Passwords longer than this are rejected before hashing (cheap DoS guard);
/// the policy maximum is far below it.
const MAX_LOGIN_PASSWORD_BYTES: usize = 1024;
/// Key used to throttle current-password guesses in `change_password`.
const CHANGE_PASSWORD_THROTTLE_IP: &str = "change-password";

/// Extract the token from an `Authorization: Bearer <token>` header value.
pub fn bearer_from_header(header: &str) -> Option<&str> {
    let (scheme, rest) = header.trim().split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        let t = rest.trim();
        (!t.is_empty()).then_some(t)
    } else {
        None
    }
}

/// The user, if they may act.
fn active(user: Option<SignInRow>) -> Option<SignInRow> {
    user.filter(|u| u.status == UserStatus::Active.as_str())
}

fn accountability(u: &SignInRow) -> Accountability {
    Accountability::user(u.id, u.role_id, u.admin, u.app)
}

impl AuthService {
    // ------------------------------------------------------------ login etc.

    /// Authenticate with email and password.
    ///
    /// Every failure (unknown email, wrong password, suspended or invited
    /// account, malformed input) is the same `InvalidCredentials`, takes about
    /// the same time (a dummy hash is verified for unknown accounts), and counts
    /// towards the per-(email, ip) throttle. A throttled caller gets
    /// `TooManyAttempts` without any credential check.
    pub async fn login(
        &self,
        email: &str,
        password: &str,
        ip: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<TokenPair> {
        let key = email.trim().to_lowercase();
        if let Err(retry_after) = self.limiter.check(&key, ip).await {
            return Err(AuthError::TooManyAttempts { retry_after });
        }
        // One key per address (no email). Without an address there is nothing
        // to count by.
        let ip_limiter = self.ip_limiter.as_ref().filter(|_| ip.is_some());
        if let Some(l) = ip_limiter
            && let Err(retry_after) = l.check("", ip).await
        {
            return Err(AuthError::TooManyAttempts { retry_after });
        }

        let normalized = normalize_email(email).ok();
        let row = match &normalized {
            Some(e) => self.db.sign_in_by_email(e).await?,
            None => None,
        };

        let password_ok = if password.len() > MAX_LOGIN_PASSWORD_BYTES {
            self.passwords.verify_dummy("oversized").await
        } else {
            match row.as_ref().and_then(|r| r.password_hash.as_deref()) {
                Some(hash) => self.passwords.verify(password, hash).await,
                None => self.passwords.verify_dummy(password).await,
            }
        };

        let Some(row) = active(row).filter(|_| password_ok) else {
            self.limiter.record_failure(&key, ip).await;
            if let Some(l) = ip_limiter {
                l.record_failure("", ip).await;
            }
            return Err(AuthError::InvalidCredentials);
        };
        self.limiter.record_success(&key, ip).await;

        // Upgrade the stored hash if our parameters have moved on (best effort).
        if let Some(old) = row.password_hash.as_deref()
            && self.passwords.needs_rehash(old)
            && let Ok(new_hash) = self.passwords.hash(password).await
        {
            let _ = self.db.rehash_password(row.id, old, &new_hash).await;
        }

        self.db.signed_in(row.id).await?;
        let session = Uuid::new_v4();
        let refresh = generate_refresh_token()?;
        self.db
            .add_refresh_token(NewRefreshToken {
                user_id: row.id,
                family_id: session,
                hash: &hash_token(refresh.expose()),
                ttl: self.cfg.refresh_ttl,
                user_agent: user_agent.map(|s| truncate(s, 512)),
                ip: ip.map(|s| truncate(s, 64)),
            })
            .await?;
        self.token_pair(&row, refresh, session, true)
    }

    /// Exchange a refresh token for a new access + refresh token.
    ///
    /// The presented token is consumed. Presenting a token that was already
    /// consumed (or revoked) is treated as theft: every token of its family is
    /// revoked and `TokenInvalid` is returned. (Consequence: two concurrent
    /// refreshes with the same token end the session; clients must serialise
    /// their refreshes.)
    pub async fn refresh(
        &self,
        refresh_token: &str,
        ip: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<TokenPair> {
        if !is_refresh_token(refresh_token) || refresh_token.len() > 256 {
            return Err(AuthError::TokenInvalid);
        }
        let hash = hash_token(refresh_token);
        let mut session = self.db.session().await?;
        let token = session
            .lock_refresh_token(&hash)
            .await?
            .filter(|t| hashes_equal(&t.token_hash, &hash))
            .ok_or(AuthError::TokenInvalid)?;
        let (user_id, family_id) = (token.user_id, token.family_id);
        let state = RefreshState {
            revoked: token.revoked,
            replaced: token.replaced,
            expired: token.expired,
        };

        match evaluate_refresh(state) {
            RefreshDecision::ReuseDetected => {
                session.end_token_family(family_id).await?;
                session.commit().await?; // the revocation must persist
                self.sessions_ended(vec![family_id]).await;
                tracing::warn!(%user_id, %family_id, "refresh token reuse detected; family revoked");
                Err(AuthError::TokenInvalid)
            }
            RefreshDecision::Expired => Err(AuthError::TokenExpired),
            RefreshDecision::Rotate => {
                let Some(user) = active(session.sign_in(user_id).await?) else {
                    session.end_token_family(family_id).await?;
                    session.commit().await?;
                    self.sessions_ended(vec![family_id]).await;
                    return Err(AuthError::TokenInvalid);
                };
                let secret = generate_refresh_token()?;
                let new = NewRefreshToken {
                    user_id,
                    family_id,
                    hash: &hash_token(secret.expose()),
                    ttl: self.cfg.refresh_ttl,
                    user_agent: user_agent.map(|s| truncate(s, 512)),
                    ip: ip.map(|s| truncate(s, 64)),
                };
                session.replace_refresh_token(token.id, new).await?;
                session.commit().await?;
                self.token_pair(&user, secret, family_id, false)
            }
        }
    }

    /// End a session: revokes the refresh token's whole family. Idempotent and
    /// silent about unknown tokens.
    pub async fn logout(&self, refresh_token: &str) -> Result<()> {
        if !is_refresh_token(refresh_token) || refresh_token.len() > 256 {
            return Ok(());
        }
        let hash = hash_token(refresh_token);
        // The session ends even when its tokens were already revoked (a
        // logout after a reuse was detected), so it is named whatever the
        // update touched.
        let Some(family) = self.db.refresh_token_family(&hash).await? else {
            return Ok(());
        };
        self.db.end_token_family(family).await?;
        self.sessions_ended(vec![family]).await;
        Ok(())
    }

    /// Revoke every refresh token (all sessions) of a user.
    pub async fn revoke_all_sessions(&self, user_id: Uuid) -> Result<u64> {
        let mut session = self.db.session().await?;
        let ended = session.revoke_refresh_tokens(user_id).await?;
        session.commit().await?;
        let revoked = ended.len() as u64;
        self.sessions_ended(ended).await;
        Ok(revoked)
    }

    /// Delete refresh tokens that expired before now. Run it periodically.
    pub async fn purge_expired_tokens(&self) -> Result<u64> {
        Ok(self.db.purge_refresh_tokens().await?)
    }

    /// Vault access requires a current human administrator and a real password login.
    pub async fn recent_admin(&self, token: &str) -> Result<Uuid> {
        let claims = self.jwt.verify(token)?;
        let now = jsonwebtoken::get_current_timestamp();
        if !claims.password_login
            || !claims.admin
            || claims.iat > now
            || now - claims.iat >= 300
            || now >= claims.exp
        {
            return Err(AuthError::TokenInvalid);
        }
        if let (Some(cache), Some(sid)) = (&self.revocations, claims.sid)
            && cache.is_revoked(sid).await
        {
            return Err(AuthError::TokenInvalid);
        }
        let user = active(self.db.sign_in(claims.sub).await?)
            .filter(|u| u.admin)
            .ok_or(AuthError::TokenInvalid)?;
        Ok(user.id)
    }

    fn token_pair(
        &self,
        user: &SignInRow,
        refresh: SecretString,
        session: Uuid,
        password_login: bool,
    ) -> Result<TokenPair> {
        let (access, claims) = self.jwt.issue_for_session(
            user.id,
            user.role_id,
            user.admin,
            user.app,
            session,
            password_login,
        )?;
        Ok(TokenPair {
            access_token: SecretString::new(access),
            refresh_token: refresh,
            expires_in: claims.exp.saturating_sub(claims.iat),
        })
    }

    // ------------------------------------------------------------ API tokens

    /// Create a static API token acting as `user_id`. The plaintext is in the
    /// result and never retrievable again; only its sha256 is stored.
    pub async fn create_api_token(
        &self,
        user_id: Uuid,
        name: &str,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<CreatedApiToken> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 100 {
            return Err(AuthError::invalid("token name must be 1 to 100 characters"));
        }
        if expires_at.is_some_and(|t| t <= Utc::now()) {
            return Err(AuthError::invalid("expiry must be in the future"));
        }
        let token = generate_api_token()?;
        let hash = hash_token(token.expose());
        let prefix = api_token_display_prefix(token.expose());
        let stored = self
            .db
            .add_token(
                TokenOf::User,
                NewTokenRow {
                    owner_id: user_id,
                    name,
                    hash: &hash,
                    prefix: &prefix,
                    expires_at,
                },
            )
            .await?;
        Ok(CreatedApiToken {
            info: stored.ok_or(AuthError::NotFound("user"))?.into(),
            token,
        })
    }

    pub async fn revoke_api_token(&self, token_id: Uuid) -> Result<()> {
        if !self.db.revoke_token(TokenOf::User, token_id, None).await? {
            return Err(AuthError::NotFound("api token"));
        }
        Ok(())
    }

    pub async fn list_api_tokens(&self, user_id: Uuid) -> Result<Vec<ApiTokenInfo>> {
        let tokens = self.db.tokens(TokenOf::User, user_id).await?;
        Ok(tokens.into_iter().map(ApiTokenInfo::from).collect())
    }

    // --------------------------------------------------------------- bearer

    /// Authenticate a bearer credential: an access JWT, an API token
    /// (`contentera_pat_...`) or an agent token (`contentera_agt_...`, see ADR-010). Pass the bare token, without the `Bearer ` prefix
    /// (see [`bearer_from_header`]).
    ///
    /// JWTs are verified statelessly unless `revalidate_jwt` is set: a
    /// suspended user's access token remains accepted until it expires (at most
    /// `access_ttl`), and so does the role in it. An administrator's JWT is
    /// always checked against the database: in those minutes a demoted
    /// administrator could give themselves the rights back for good. API tokens are always checked against
    /// the database (revocation, expiry, user status, current role).
    pub async fn verify_bearer(&self, token: &str) -> Result<Accountability> {
        let token = token.trim();
        if is_api_token(token) {
            return self.verify_api_token(token).await;
        }
        if is_agent_token(token) {
            return self.verify_agent_token(token).await;
        }
        if token.matches('.').count() != 2 {
            return Err(AuthError::TokenInvalid);
        }
        let claims = self.jwt.verify(token)?;
        if let (Some(cache), Some(sid)) = (&self.revocations, claims.sid)
            && cache.is_revoked(sid).await
        {
            return Err(AuthError::TokenInvalid);
        }
        if self.cfg.revalidate_jwt || claims.admin {
            let user = active(self.db.sign_in(claims.sub).await?).ok_or(AuthError::TokenInvalid)?;
            return Ok(accountability(&user));
        }
        Ok(Accountability::user(
            claims.sub,
            claims.role,
            claims.admin,
            claims.app,
        ))
    }

    /// Like [`verify_bearer`](Self::verify_bearer), recording the client address.
    pub async fn verify_bearer_from(
        &self,
        token: &str,
        ip: Option<&str>,
    ) -> Result<Accountability> {
        Ok(self
            .verify_bearer(token)
            .await?
            .with_ip(ip.map(str::to_string)))
    }

    async fn verify_api_token(&self, token: &str) -> Result<Accountability> {
        if token.len() > 256 {
            return Err(AuthError::TokenInvalid);
        }
        let hash = hash_token(token);
        let found = self
            .db
            .user_token(&hash)
            .await?
            .ok_or(AuthError::TokenInvalid)?;
        Self::check_token(&found.token, &hash)?;
        let user = active(Some(found.user)).ok_or(AuthError::TokenInvalid)?;
        self.token_used(TokenOf::User, &found.token).await;
        Ok(accountability(&user))
    }

    /// Whether a stored long-lived token is the presented one and still valid.
    pub(crate) fn check_token(token: &TokenState, hash: &[u8]) -> Result<()> {
        if !hashes_equal(&token.token_hash, hash) || token.revoked {
            return Err(AuthError::TokenInvalid);
        }
        if token.expired {
            return Err(AuthError::TokenExpired);
        }
        Ok(())
    }

    /// Best effort, and at most once a minute per token.
    pub(crate) async fn token_used(&self, of: TokenOf, token: &TokenState) {
        if token.touch
            && let Err(e) = self.db.token_used(of, token.token_id).await
        {
            tracing::debug!(error = %e, "could not update when a token was last used");
        }
    }

    // ------------------------------------------------------------- passwords

    /// Change a password after checking the current one. Revokes ALL refresh
    /// tokens of the user (other devices must log in again).
    pub async fn change_password(
        &self,
        user_id: Uuid,
        current_password: &str,
        new_password: &str,
    ) -> Result<()> {
        let user = self
            .db
            .sign_in(user_id)
            .await?
            .ok_or(AuthError::NotFound("user"))?;
        let (email, hash) = (user.email, user.password_hash);

        let throttle_ip = Some(CHANGE_PASSWORD_THROTTLE_IP);
        if let Err(retry_after) = self.limiter.check(&email, throttle_ip).await {
            return Err(AuthError::TooManyAttempts { retry_after });
        }
        let ok = match hash.as_deref() {
            Some(h) if current_password.len() <= MAX_LOGIN_PASSWORD_BYTES => {
                self.passwords.verify(current_password, h).await
            }
            _ => {
                let capped = if current_password.len() > MAX_LOGIN_PASSWORD_BYTES {
                    "oversized"
                } else {
                    current_password
                };
                self.passwords.verify_dummy(capped).await
            }
        };
        if !ok {
            self.limiter.record_failure(&email, throttle_ip).await;
            return Err(AuthError::InvalidCredentials);
        }
        self.limiter.record_success(&email, throttle_ip).await;
        self.set_password(user_id, new_password).await
    }

    /// Set a password without knowing the old one (administrative reset or
    /// completing an invitation). Applies the password policy and revokes all
    /// refresh tokens of the user.
    pub async fn set_password(&self, user_id: Uuid, new_password: &str) -> Result<()> {
        let email = self.get_user(user_id).await?.email;
        validate_password(new_password, Some(&email))?;
        let hash = self.passwords.hash(new_password).await?;
        let mut session = self.db.session().await?;
        session.set_password(user_id, &hash).await?;
        let ended = session.revoke_refresh_tokens(user_id).await?;
        session.commit().await?;
        self.sessions_ended(ended).await;
        Ok(())
    }

    // -------------------------------------------------------------- bootstrap

    /// Create the built-in Administrator role and, only if the database has no
    /// users at all, the first administrator. Idempotent and safe to call at
    /// every startup and from several nodes at once (serialised by an advisory
    /// lock); once any user exists it changes nothing except re-creating a
    /// missing built-in role.
    pub async fn bootstrap_admin(&self, email: &str, password: &str) -> Result<BootstrapOutcome> {
        let email = normalize_email(email)?;

        // Cheap pre-check so a startup with existing users never pays for a hash
        // or fails on a password that is no longer relevant.
        let hash = if self.db.has_users().await? {
            None
        } else {
            validate_password(password, Some(&email))?;
            Some(self.passwords.hash(password).await?)
        };

        let mut session = self.db.session().await?;
        session.lock_first_user().await?;
        let admin_role_id = administrator_role(&mut session).await?;
        let mut created_user = None;
        if !session.has_users().await? {
            let hash = match hash {
                Some(h) => h,
                // Users disappeared between the pre-check and the lock (rare).
                None => {
                    validate_password(password, Some(&email))?;
                    self.passwords.hash(password).await?
                }
            };
            let stored = session
                .add_user(NewUserRow {
                    email: &email,
                    password_hash: Some(&hash),
                    first_name: None,
                    last_name: None,
                    status: UserStatus::Active.as_str(),
                    role_id: Some(admin_role_id),
                })
                .await?;
            created_user = Some(stored_user(stored)?);
        }
        session.commit().await?;
        if let Some(u) = &created_user {
            tracing::info!(user_id = %u.id, "bootstrapped first administrator");
        }
        Ok(BootstrapOutcome {
            admin_role_id,
            created_user,
        })
    }

    /// Convenience used by tests and tooling: create a user with the built-in
    /// administrator role.
    pub async fn create_admin_user(&self, email: &str, password: &str) -> Result<User> {
        let role = self.bootstrap_admin_role().await?;
        self.create_user(NewUser::new(email, password).with_role(role))
            .await
    }

    /// Ensure the built-in Administrator role exists and return its id.
    pub async fn bootstrap_admin_role(&self) -> Result<Uuid> {
        let mut session = self.db.session().await?;
        let id = administrator_role(&mut session).await?;
        session.commit().await?;
        Ok(id)
    }
}

async fn administrator_role(session: &mut Session) -> Result<Uuid> {
    let role = session.administrator_role(ADMIN_ROLE_NAME).await?;
    role.ok_or_else(|| {
        AuthError::Config(
            "a non-built-in role named Administrator already exists; rename it".into(),
        )
    })
}

/// At most the first `max` characters.
fn truncate(s: &str, max: usize) -> &str {
    s.char_indices().nth(max).map_or(s, |(end, _)| &s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearer_header_parsing() {
        assert_eq!(bearer_from_header("Bearer abc"), Some("abc"));
        assert_eq!(bearer_from_header("bearer   abc "), Some("abc"));
        assert_eq!(bearer_from_header("BEARER abc"), Some("abc"));
        assert_eq!(bearer_from_header("Basic abc"), None);
        assert_eq!(bearer_from_header("Bearer"), None);
        assert_eq!(bearer_from_header("Bearer "), None);
        assert_eq!(bearer_from_header(""), None);
    }

    #[test]
    fn truncating_counts_characters() {
        assert_eq!(truncate("héllo", 2), "hé");
        assert_eq!(truncate("hi", 2), "hi");
        assert_eq!(truncate("", 2), "");
    }
}
