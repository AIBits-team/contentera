//! Signing in at a provider instead of pasting a key.
//!
//! The browser goes to the provider and comes back to the AI models page with
//! a code. The page sends the code here together with the verifier that this
//! server made at the start (PKCE), so a code alone is worth nothing.
//!
//! OpenRouter answers with a key of its own for Contentera. ChatGPT answers
//! with tokens that use the person's own plan and have to be renewed. OpenAI
//! allows that for apps that run on the person's computer, which is why the
//! way back is always `127.0.0.1`.

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, jwk::JwkSet};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{Ai, Provider, Trouble, brief, short};

const OPENAI: &str = "https://auth.openai.com";
const OPENAI_API: &str = "https://api.openai.com/v1";
/// Stands for the client that OpenAI makes for a person at the first sign-in.
const NEW_CLIENT: &str = "dynamic_agent_client";
const USE_PLAN: &str = "chatgpt.tokens.use.direct";
/// A token is renewed when it has less than this left, in seconds.
const EARLY: i64 = 120;

/// Tokens of a person's ChatGPT account. Kept like a key.
#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub client: String,
    pub person: String,
    pub access: String,
    pub refresh: String,
    /// Tells OpenAI at the next sign-in who it was.
    pub id_token: String,
    /// Seconds since 1970.
    pub until: i64,
}

impl Account {
    pub fn fresh(&self) -> bool {
        self.until - EARLY > Utc::now().timestamp()
    }
}

/// Where the browser goes, and what it has to bring back.
#[derive(Serialize)]
pub struct Start {
    pub url: String,
    pub state: String,
    pub verifier: String,
    pub nonce: String,
}

/// What the browser brings back.
#[derive(Deserialize)]
pub struct Back {
    pub code: String,
    pub verifier: String,
    #[serde(default)]
    pub nonce: String,
    pub redirect: String,
    /// ChatGPT: the client that was made for this person.
    #[serde(default)]
    pub client_id: Option<String>,
}

fn random() -> Result<String, Trouble> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Trouble::Said("no random numbers".into()))?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

/// Whether the provider can send a person back to this address.
pub fn returns_to(provider: Provider, redirect: &str) -> Result<(), &'static str> {
    let url = Url::parse(redirect).map_err(|_| "this is not an address")?;
    let here = matches!(url.host_str(), Some("localhost" | "127.0.0.1"));
    match provider {
        Provider::ChatGpt if url.scheme() == "http" && url.host_str() == Some("127.0.0.1") => {
            Ok(())
        }
        Provider::ChatGpt => {
            Err("signing in with ChatGPT works only while Contentera runs on your own computer")
        }
        Provider::OpenRouter if url.scheme() == "https" || (here && url.scheme() == "http") => {
            Ok(())
        }
        Provider::OpenRouter => Err("signing in with OpenRouter needs https"),
        _ => Err("this provider has no sign-in; paste a key"),
    }
}

/// `earlier`: the account that signs in again.
pub fn start(
    provider: Provider,
    redirect: &str,
    host: Uuid,
    earlier: Option<&Account>,
) -> Result<Start, Trouble> {
    let (state, verifier, nonce) = (random()?, random()?, random()?);
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let host = format!("urn:uuid:{host}");
    let mut fields = vec![
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
        ("state", &state),
    ];
    let page = if provider == Provider::ChatGpt {
        fields.extend([
            ("response_type", "code"),
            ("redirect_uri", redirect),
            (
                "scope",
                "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
            ),
            ("resource", OPENAI_API),
            ("nonce", &nonce),
            ("ext_agent_host_id", &host),
        ]);
        match earlier {
            Some(a) => fields.extend([
                ("client_id", a.client.as_str()),
                ("id_token_hint", &a.id_token),
            ]),
            None => fields.extend([("client_id", NEW_CLIENT), ("agent_name_hint", "Contentera")]),
        }
        format!("{OPENAI}/api/accounts/authorize")
    } else {
        fields.extend([("callback_url", redirect), ("key_label", "Contentera")]);
        "https://openrouter.ai/auth".to_string()
    };
    let url = Url::parse_with_params(&page, fields).map_err(|e| Trouble::Said(e.to_string()))?;
    Ok(Start {
        url: url.into(),
        state,
        verifier,
        nonce,
    })
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: Option<i64>,
    scope: Option<String>,
}

#[derive(Deserialize)]
struct Person {
    sub: String,
    #[serde(default)]
    nonce: String,
}

impl Tokens {
    fn until(&self) -> i64 {
        Utc::now().timestamp() + self.expires_in.unwrap_or(3600)
    }
}

/// OpenAI will not take this refresh token again.
const OVER: [&str; 6] = [
    "invalid_grant",
    "invalid_refresh_token",
    "token_expired",
    "refresh_token_expired",
    "refresh_token_invalidated",
    "refresh_token_reused",
];

impl Ai {
    fn accounts(&self) -> &str {
        self.options.accounts.as_deref().unwrap_or(OPENAI)
    }

    /// The key that OpenRouter made for Contentera.
    pub async fn openrouter_key(&self, back: &Back) -> Result<String, Trouble> {
        let address = self.addresses(Provider::OpenRouter, None)?.remove(0);
        let url = format!("{}/auth/keys", address.as_str().trim_end_matches('/'));
        let body = serde_json::json!({ "code": back.code, "code_verifier": back.verifier,
            "code_challenge_method": "S256" });
        let answer = Self::json(self.known.post(url).json(&body)).await?;
        let key = answer["key"].as_str().ok_or(Trouble::NotAnAi)?;
        Ok(key.to_string())
    }

    async fn tokens(&self, form: &[(&str, &str)]) -> Result<Tokens, Trouble> {
        let url = format!("{}/api/accounts/oauth/token", self.accounts());
        let request = self.known.post(url).form(form);
        let request = request.timeout(std::time::Duration::from_secs(20));
        let response = request.send().await.map_err(|e| {
            tracing::info!(error = %e.without_url(), "the sign-in of OpenAI could not be reached");
            Trouble::Unreachable
        })?;
        let status = response.status();
        if status.is_success() {
            return response.json().await.map_err(|_| Trouble::NotAnAi);
        }
        let said: Value = serde_json::from_slice(&short(response).await).unwrap_or(Value::Null);
        let error = &said["error"];
        let code = error.as_str().or(error["code"].as_str()).unwrap_or("");
        Err(match status.as_u16() {
            _ if OVER.contains(&code) => Trouble::SignedOut,
            429 | 500.. => Trouble::Busy,
            _ => Trouble::Said(brief(if code.is_empty() {
                "the sign-in did not work"
            } else {
                code
            })),
        })
    }

    async fn openid(&self) -> Result<Value, Trouble> {
        let url = format!("{}/.well-known/openid-configuration", self.accounts());
        Self::json(self.known.get(url)).await
    }

    /// Who signed in, when OpenAI signed the token for this client.
    async fn person(&self, token: &str, client: &str) -> Result<Person, Trouble> {
        let bad = |why: &str| {
            tracing::warn!(why, "an ID token of OpenAI was not accepted");
            Trouble::Said("the sign-in could not be verified".into())
        };
        let header = jsonwebtoken::decode_header(token).map_err(|e| bad(&e.to_string()))?;
        if !matches!(
            header.alg,
            Algorithm::RS256 | Algorithm::PS256 | Algorithm::ES256 | Algorithm::EdDSA
        ) {
            return Err(bad("algorithm"));
        }
        let config = self.openid().await?;
        let keys = config["jwks_uri"].as_str().ok_or_else(|| bad("no keys"))?;
        let keys: JwkSet = serde_json::from_value(Self::json(self.known.get(keys)).await?)
            .map_err(|e| bad(&e.to_string()))?;
        let key = header.kid.as_deref().and_then(|kid| keys.find(kid));
        let key = key.ok_or_else(|| bad("unknown key"))?;
        let key = DecodingKey::from_jwk(key).map_err(|e| bad(&e.to_string()))?;
        let mut rules = Validation::new(header.alg);
        rules.set_audience(&[client]);
        rules.set_issuer(&[self.accounts()]);
        rules.set_required_spec_claims(&["exp", "aud", "iss", "sub"]);
        let read = jsonwebtoken::decode::<Person>(token, &key, &rules);
        Ok(read.map_err(|e| bad(&e.to_string()))?.claims)
    }

    pub async fn chatgpt_account(
        &self,
        back: &Back,
        earlier: Option<&Account>,
    ) -> Result<Account, Trouble> {
        let other = || Trouble::Said("this is another ChatGPT account".into());
        let client = match (earlier, back.client_id.as_deref()) {
            (Some(a), None) => a.client.as_str(),
            (Some(a), Some(c)) if a.client == c => c,
            (Some(_), Some(_)) => return Err(other()),
            (None, Some(c)) if c != NEW_CLIENT => c,
            (None, _) => return Err(Trouble::Said("the sign-in is incomplete".into())),
        };
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", &back.code),
            ("code_verifier", &back.verifier),
            ("redirect_uri", &back.redirect),
            ("resource", OPENAI_API),
        ];
        let found = self.tokens(&form).await?;
        let scopes = found.scope.as_deref().unwrap_or("");
        if !scopes.split(' ').any(|s| s == USE_PLAN) {
            return Err(Trouble::Said(
                "it was not allowed to use your ChatGPT plan".into(),
            ));
        }
        let until = found.until();
        let (Some(refresh), Some(id_token)) = (found.refresh_token, found.id_token) else {
            return Err(Trouble::Said("the sign-in is incomplete".into()));
        };
        let person = self.person(&id_token, client).await?;
        if back.nonce.is_empty() || person.nonce != back.nonce {
            return Err(Trouble::Said("the sign-in could not be verified".into()));
        }
        if earlier.is_some_and(|a| a.person != person.sub) {
            return Err(other());
        }
        Ok(Account {
            client: client.to_string(),
            person: person.sub,
            access: found.access_token,
            refresh,
            id_token,
            until,
        })
    }

    /// New tokens for old ones. The old refresh token ends here.
    pub async fn renew(&self, old: &Account) -> Result<Account, Trouble> {
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", &old.client),
            ("refresh_token", &old.refresh),
            ("resource", OPENAI_API),
        ];
        let found = self.tokens(&form).await?;
        Ok(Account {
            until: found.until(),
            access: found.access_token,
            refresh: found.refresh_token.unwrap_or_else(|| old.refresh.clone()),
            // One that comes with a renewal is not verified, so the first stays.
            ..old.clone()
        })
    }

    /// Tell OpenAI that these tokens are no longer used.
    pub async fn sign_out(&self, account: &Account) -> Result<(), Trouble> {
        let config = self.openid().await?;
        let url = config["revocation_endpoint"].as_str();
        let request = self.known.post(url.ok_or(Trouble::NotAnAi)?).form(&[
            ("token", account.refresh.as_str()),
            ("token_type_hint", "refresh_token"),
            ("client_id", &account.client),
        ]);
        Self::send(request.timeout(std::time::Duration::from_secs(10))).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_back() {
        let ok = |p, url| returns_to(p, url).is_ok();
        assert!(ok(Provider::ChatGpt, "http://127.0.0.1:8081/x"));
        assert!(!ok(Provider::ChatGpt, "http://localhost:8081/x"));
        assert!(!ok(Provider::ChatGpt, "https://cms.example.com/x"));
        assert!(ok(Provider::OpenRouter, "https://cms.example.com/x"));
        assert!(ok(Provider::OpenRouter, "http://localhost:8081/x"));
        assert!(!ok(Provider::OpenRouter, "http://192.168.1.4/x"));
        assert!(!ok(Provider::Anthropic, "https://cms.example.com/x"));
    }

    #[test]
    fn the_first_sign_in_and_the_next() {
        let back = "http://127.0.0.1:8081/developer/ai-models";
        let query = |earlier: Option<&Account>| {
            let s = start(Provider::ChatGpt, back, Uuid::nil(), earlier).unwrap();
            let url = Url::parse(&s.url).unwrap();
            let q: std::collections::HashMap<String, String> =
                url.query_pairs().into_owned().collect();
            let hash = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(s.verifier.as_bytes()));
            assert_eq!(q["code_challenge"], hash);
            assert_eq!((&q["state"], &q["nonce"]), (&s.state, &s.nonce));
            q
        };
        let first = query(None);
        assert_eq!(first["client_id"], NEW_CLIENT);
        assert_eq!(first["agent_name_hint"], "Contentera");
        assert_eq!(first["redirect_uri"], back);
        let account = Account {
            client: "oaiapp_1".into(),
            person: "p".into(),
            access: "a".into(),
            refresh: "r".into(),
            id_token: "i".into(),
            until: 0,
        };
        assert!(!account.fresh());
        let next = query(Some(&account));
        assert_eq!(next["client_id"], "oaiapp_1");
        assert_eq!(next["id_token_hint"], "i");
        assert!(!next.contains_key("agent_name_hint"));
    }
}
