ALTER TABLE ochna_omni_channels DROP CONSTRAINT IF EXISTS ochna_omni_channels_kind_check;
ALTER TABLE ochna_omni_channels ADD CONSTRAINT ochna_omni_channels_kind_check
    CHECK (kind IN ('telegram', 'facebook', 'mastodon', 'linkedin', 'zalo', 'x', 'youtube', 'tiktok', 'custom_http'));
