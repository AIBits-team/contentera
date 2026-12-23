ALTER TABLE ochna_change_sets DROP CONSTRAINT ochna_change_sets_risk_check,
    ADD CHECK (risk IN ('instant','rewrite','destructive','code'));
ALTER TABLE ochna_change_ops DROP CONSTRAINT ochna_change_ops_class_check,
    DROP CONSTRAINT ochna_change_ops_kind_check,
    ADD CHECK (class IN ('instant','rewrite','destructive','code')),
    ADD CHECK (kind IN ('schema','item_create','item_update','item_delete','item_restore',
                        'permission','publish','plugin_install','plugin_remove'));

CREATE TABLE ochna_plugins (
    name text PRIMARY KEY,
    installation uuid NOT NULL UNIQUE,
    package jsonb NOT NULL
);
