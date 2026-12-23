-- Extension operations (ChangeOp::Ext) and the security risk class (ADR-020, ADR-030).
ALTER TABLE ochna_change_sets DROP CONSTRAINT IF EXISTS ochna_change_sets_risk_check,
    ADD CONSTRAINT ochna_change_sets_risk_check
        CHECK (risk IN ('instant','rewrite','destructive','security','code'));
ALTER TABLE ochna_change_ops DROP CONSTRAINT IF EXISTS ochna_change_ops_class_check,
    DROP CONSTRAINT IF EXISTS ochna_change_ops_kind_check,
    ADD CONSTRAINT ochna_change_ops_class_check
        CHECK (class IN ('instant','rewrite','destructive','security','code')),
    ADD CONSTRAINT ochna_change_ops_kind_check
        CHECK (kind IN ('schema','item_create','item_update','item_delete','item_restore',
                        'permission','publish','plugin_install','plugin_remove','ext'));
