//! Public redirects use only destinations frozen at approval. No visitor identifiers.
use crate::{Omni, OmniError, Result};
use serde_json::{Value, json};
use uuid::Uuid;

impl Omni {
    pub(crate) fn tracked_link(
        &self,
        link: Option<&str>,
        token: Uuid,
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
        Ok(Some((format!("{prefix}{token}"), dest.to_string())))
    }

    pub async fn redirect_link(&self, token: Uuid, count: bool) -> Result<Option<String>> {
        let sql = if count {
            "UPDATE ochna_omni_links l SET clicks=l.clicks+1 FROM ochna_omni_deliveries d
             WHERE l.token=$1 AND d.id=l.delivery_id AND d.state IN ('sending','sent') RETURNING l.destination"
        } else {
            "SELECT l.destination FROM ochna_omni_links l JOIN ochna_omni_deliveries d ON d.id=l.delivery_id
             WHERE l.token=$1 AND d.state IN ('sending','sent')"
        };
        Ok(sqlx::query_scalar(sql)
            .bind(token)
            .fetch_optional(&self.pool)
            .await?)
    }

    pub async fn click_report(&self) -> Result<Value> {
        let report: Value=sqlx::query_scalar(
          "WITH totals AS (
             SELECT d.channel_id,d.post_id,l.clicks FROM ochna_omni_links l
             JOIN ochna_omni_deliveries d ON d.id=l.delivery_id WHERE d.sent_at IS NOT NULL
           )
           SELECT jsonb_build_object(
              'total',COALESCE(sum(clicks),0),'links',count(*),
              'channels',COALESCE((SELECT jsonb_agg(c) FROM (
                SELECT channel_id AS id,sum(clicks) AS clicks FROM totals GROUP BY channel_id ORDER BY clicks DESC,channel_id LIMIT 10
              ) c),'[]'),
              'posts',COALESCE((SELECT jsonb_agg(p) FROM (
                SELECT t.post_id AS id,left(coalesce(nullif(p.title,''),nullif(p.body,''),'Linked post'),90) AS label,t.clicks
                FROM (SELECT post_id,sum(clicks) AS clicks FROM totals GROUP BY post_id ORDER BY clicks DESC,post_id LIMIT 10) t
                JOIN ochna_omni_posts p ON p.id=t.post_id ORDER BY t.clicks DESC,t.post_id
              ) p),'[]')
           ) FROM totals"
        ).fetch_one(&self.pool).await?;
        Ok(json!({"enabled":self.cfg.tracking_base.is_some(),"report":report}))
    }
}
