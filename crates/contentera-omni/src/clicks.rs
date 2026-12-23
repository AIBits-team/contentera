//! Tracked links (ADR-034). Public redirects use only destinations frozen at
//! approval. No addresses and no cookies are stored: a visitor is a keyed
//! hash of (day, address, browser) whose rows are dropped after two days, so
//! unique visitors are counted per day and nobody is followed across days.
//! Link-preview fetchers (the platforms' own crawlers) are counted apart.
use crate::{Omni, OmniError, Result, channel::Kind};
use serde_json::{Value, json};
use uuid::Uuid;

/// Who followed a link, as the server saw it. Neither part is stored.
#[derive(Debug, Clone, Default)]
pub struct Visit {
    /// Count it (a `GET`; `HEAD` only answers where the link goes).
    pub count: bool,
    /// The client's address, when known.
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

/// User-agent words of link-preview fetchers and other robots. The platforms
/// fetch a link when it is posted; that is not a person clicking.
const ROBOTS: [&str; 21] = [
    "facebookexternalhit",
    "facebot",
    "meta-externalagent",
    "telegrambot",
    "twitterbot",
    "linkedinbot",
    "slackbot",
    "discordbot",
    "whatsapp",
    "skypeuripreview",
    "mastodon/",
    "pleroma",
    "misskey",
    "googlebot",
    "bingbot",
    "applebot",
    "yandex",
    "bot/",
    "crawler",
    "spider",
    "preview",
];

/// A link preview or another robot (also: no user agent at all).
pub fn is_robot(user_agent: Option<&str>) -> bool {
    let Some(ua) = user_agent.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let ua = ua.to_ascii_lowercase();
    ROBOTS.iter().any(|w| ua.contains(w)) || ua.ends_with("bot") || ua.contains("bot ")
}

/// Add `utm_source`, `utm_medium` and `utm_campaign` unless the link already
/// carries any `utm_` parameter (then the author's tagging is kept as is).
pub fn with_utm(dest: &url::Url, kind: Option<Kind>, campaign: &str) -> url::Url {
    if dest.query_pairs().any(|(k, _)| k.starts_with("utm_")) {
        return dest.clone();
    }
    let mut out = dest.clone();
    {
        let mut q = out.query_pairs_mut();
        if let Some(kind) = kind {
            q.append_pair("utm_source", kind.as_str());
        }
        q.append_pair("utm_medium", "social");
        q.append_pair("utm_campaign", campaign);
    }
    out
}

impl Omni {
    /// The public link and the frozen destination of one delivery. `kind`
    /// and `campaign` tag the destination (UTM); `None` keeps it untagged.
    pub(crate) fn tracked_link(
        &self,
        link: Option<&str>,
        token: Uuid,
        utm: Option<(Option<Kind>, &str)>,
    ) -> Result<Option<(String, String)>> {
        let (Some(base), Some(raw)) = (&self.cfg.tracking_base, link) else {
            return Ok(None);
        };
        let dest = url::Url::parse(raw).map_err(|_| OmniError::invalid("invalid link"))?;
        if !matches!(dest.scheme(), "http" | "https")
            || dest.host().is_none()
            || !dest.username().is_empty()
            || dest.password().is_some()
        {
            return Err(OmniError::invalid(
                "Tracked links require an HTTP(S) destination without credentials",
            ));
        }
        let prefix = format!("{base}/omni/c/");
        if dest.as_str().starts_with(&prefix) {
            return Err(OmniError::invalid(
                "Use the original destination instead of a tracking link",
            ));
        }
        let dest = match utm {
            Some((kind, campaign)) => with_utm(&dest, kind, campaign),
            None => dest,
        };
        Ok(Some((format!("{prefix}{token}"), dest.to_string())))
    }

    /// Where a tracking link goes; counts the visit when asked.
    pub async fn redirect_link(&self, token: Uuid, visit: Visit) -> Result<Option<String>> {
        let destination: Option<String> = sqlx::query_scalar(
            "SELECT l.destination FROM ochna_omni_links l JOIN ochna_omni_deliveries d ON d.id=l.delivery_id
             WHERE l.token=$1 AND d.state IN ('sending','sent')",
        )
        .bind(token)
        .fetch_optional(self.db.pool())
        .await?;
        if destination.is_none() || !visit.count {
            return Ok(destination);
        }
        let robot = is_robot(visit.user_agent.as_deref());
        let mut tx = self.db.pool().begin().await?;
        let day: chrono::NaiveDate = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'UTC')::date")
            .fetch_one(&mut *tx)
            .await?;
        if robot {
            sqlx::query("UPDATE ochna_omni_links SET previews=previews+1 WHERE token=$1")
                .bind(token)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "INSERT INTO ochna_omni_click_days(token,day,previews) VALUES($1,$2,1)
                 ON CONFLICT (token,day) DO UPDATE SET previews=ochna_omni_click_days.previews+1",
            )
            .bind(token)
            .bind(day)
            .execute(&mut *tx)
            .await?;
        } else {
            let day_text = day.to_string();
            let visitor = self.vault.keyed_hash(
                "omni-click-visitor",
                &[
                    day_text.as_bytes(),
                    token.as_bytes(),
                    visit.ip.as_deref().unwrap_or("").as_bytes(),
                    visit.user_agent.as_deref().unwrap_or("").as_bytes(),
                ],
            );
            let new_visitor = sqlx::query(
                "INSERT INTO ochna_omni_click_visitors(token,day,visitor) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            )
            .bind(token)
            .bind(day)
            .bind(&visitor[..])
            .execute(&mut *tx)
            .await?
            .rows_affected() as i64;
            sqlx::query("UPDATE ochna_omni_links SET clicks=clicks+1 WHERE token=$1")
                .bind(token)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "INSERT INTO ochna_omni_click_days(token,day,clicks,unique_visitors) VALUES($1,$2,1,$3)
                 ON CONFLICT (token,day) DO UPDATE SET clicks=ochna_omni_click_days.clicks+1,
                   unique_visitors=ochna_omni_click_days.unique_visitors+EXCLUDED.unique_visitors",
            )
            .bind(token)
            .bind(day)
            .bind(new_visitor)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(destination)
    }

    /// Drop visitor hashes older than yesterday (UTC). Returns rows removed.
    pub async fn purge_click_visitors(&self) -> Result<u64> {
        Ok(sqlx::query(
            "DELETE FROM ochna_omni_click_visitors WHERE day < (now() AT TIME ZONE 'UTC')::date - 1",
        )
        .execute(self.db.pool())
        .await?
        .rows_affected())
    }

    pub async fn click_report(&self) -> Result<Value> {
        let report: Value=sqlx::query_scalar(
          "WITH totals AS (
             SELECT d.channel_id,d.post_id,l.clicks,l.previews FROM ochna_omni_links l
             JOIN ochna_omni_deliveries d ON d.id=l.delivery_id WHERE d.sent_at IS NOT NULL
           )
           SELECT jsonb_build_object(
              'total',COALESCE(sum(clicks),0),'previews',COALESCE(sum(previews),0),'links',count(*),
              'channels',COALESCE((SELECT jsonb_agg(c) FROM (
                SELECT channel_id AS id,sum(clicks) AS clicks FROM totals GROUP BY channel_id ORDER BY clicks DESC,channel_id LIMIT 10
              ) c),'[]'),
              'posts',COALESCE((SELECT jsonb_agg(p) FROM (
                SELECT t.post_id AS id,left(coalesce(nullif(p.title,''),nullif(p.body,''),'Linked post'),90) AS label,t.clicks
                FROM (SELECT post_id,sum(clicks) AS clicks FROM totals GROUP BY post_id ORDER BY clicks DESC,post_id LIMIT 10) t
                JOIN ochna_omni_posts p ON p.id=t.post_id ORDER BY t.clicks DESC,t.post_id
              ) p),'[]'),
              'days',COALESCE((SELECT jsonb_agg(x ORDER BY x.day) FROM (
                SELECT day,sum(clicks)::int8 AS clicks,sum(unique_visitors)::int8 AS unique_visitors,sum(previews)::int8 AS previews
                FROM ochna_omni_click_days WHERE day > (now() AT TIME ZONE 'UTC')::date - 30 GROUP BY day
              ) x),'[]')
           ) FROM totals"
        ).fetch_one(self.db.pool()).await?;
        Ok(json!({"enabled":self.cfg.tracking_base.is_some(),"report":report}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_and_robots_are_not_people() {
        for ua in [
            "facebookexternalhit/1.1 (+http://www.facebook.com/externalhit_uatext.php)",
            "TelegramBot (like TwitterBot)",
            "Mastodon/4.3.0 (http.rb/5.2.0; +https://mastodon.social/)",
            "LinkedInBot/1.0 (compatible; Mozilla/5.0; Apache-HttpClient +http://www.linkedin.com)",
            "Slackbot-LinkExpanding 1.0 (+https://api.slack.com/robots)",
            "",
        ] {
            assert!(is_robot(Some(ua)), "{ua}");
        }
        assert!(is_robot(None));
        assert!(!is_robot(Some(
            "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148"
        )));
    }

    #[test]
    fn utm_is_added_once_and_author_tags_win() {
        let u = url::Url::parse("https://example.com/trips?q=Kyoto#walk").unwrap();
        let tagged = with_utm(&u, Some(Kind::Telegram), "post-1");
        assert_eq!(
            tagged.as_str(),
            "https://example.com/trips?q=Kyoto&utm_source=telegram&utm_medium=social&utm_campaign=post-1#walk"
        );
        let own = url::Url::parse("https://example.com/?utm_source=newsletter").unwrap();
        assert_eq!(with_utm(&own, Some(Kind::X), "p"), own);
    }
}
