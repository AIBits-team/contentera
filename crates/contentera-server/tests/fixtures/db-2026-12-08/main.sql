SET statement_timeout = 0;
SET lock_timeout = 0;
SET idle_in_transaction_session_timeout = 0;
SET client_encoding = 'UTF8';
SET standard_conforming_strings = on;
SELECT pg_catalog.set_config('search_path', '', false);
SET check_function_bodies = false;
SET xmloption = content;
SET client_min_messages = warning;
SET row_security = off;
CREATE FUNCTION public.ochna_audit_append_only() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    RAISE EXCEPTION '% is append-only: % is not allowed', TG_TABLE_NAME, TG_OP
        USING ERRCODE = 'insufficient_privilege';
END
$$;
CREATE FUNCTION public.ochna_auth_notify() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM pg_notify('ochna_auth', 'permissions');
    RETURN NULL;
END;
$$;
SET default_tablespace = '';
SET default_table_access_method = heap;
CREATE TABLE public._sqlx_migrations (
    version bigint NOT NULL,
    description text NOT NULL,
    installed_on timestamp with time zone DEFAULT now() NOT NULL,
    success boolean NOT NULL,
    checksum bytea NOT NULL,
    execution_time bigint NOT NULL
);
CREATE TABLE public.c_article (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    title character varying(255) NOT NULL,
    body text,
    views integer DEFAULT 0,
    big bigint,
    price numeric,
    featured boolean,
    event_at timestamp with time zone,
    author_id uuid,
    meta jsonb,
    slug character varying(255),
    secret character varying(255),
    summary text
);
CREATE TABLE public.c_post (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    title character varying(255) NOT NULL,
    body text,
    status character varying(255) DEFAULT 'draft'::character varying NOT NULL,
    published_at timestamp with time zone,
    publish_at timestamp with time zone,
    unpublish_at timestamp with time zone
);
CREATE TABLE public.ochna_activity (
    id bigint NOT NULL,
    at timestamp with time zone DEFAULT now() NOT NULL,
    actor_kind text NOT NULL,
    actor_id uuid NOT NULL,
    on_behalf_of uuid,
    action text NOT NULL,
    collection text,
    item_key text,
    change_set_id uuid,
    ip text,
    summary jsonb DEFAULT '{}'::jsonb NOT NULL,
    CONSTRAINT ochna_activity_action_check CHECK ((action ~ '^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$'::text)),
    CONSTRAINT ochna_activity_actor_kind_check CHECK ((actor_kind = ANY (ARRAY['user'::text, 'agent'::text, 'token'::text, 'anonymous'::text, 'system'::text])))
);
CREATE SEQUENCE public.ochna_activity_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.ochna_activity_id_seq OWNED BY public.ochna_activity.id;
CREATE TABLE public.ochna_agent_tokens (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    agent_id uuid NOT NULL,
    name text NOT NULL,
    token_hash bytea NOT NULL,
    prefix text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    expires_at timestamp with time zone,
    last_used_at timestamp with time zone,
    revoked_at timestamp with time zone,
    CONSTRAINT ochna_agent_tokens_hash_len CHECK ((octet_length(token_hash) = 32))
);
CREATE TABLE public.ochna_agent_usage (
    agent_id uuid NOT NULL,
    day date NOT NULL,
    proposals integer DEFAULT 0 NOT NULL,
    tool_calls integer DEFAULT 0 NOT NULL,
    proposals_denied integer DEFAULT 0 NOT NULL,
    tool_calls_denied integer DEFAULT 0 NOT NULL
);
CREATE TABLE public.ochna_agents (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    name text NOT NULL,
    description text DEFAULT ''::text NOT NULL,
    owner_user_id uuid NOT NULL,
    status text DEFAULT 'active'::text NOT NULL,
    autonomy_level text DEFAULT 'draft'::text NOT NULL,
    cap_role_id uuid,
    max_runs_per_day integer,
    max_tokens_per_day bigint,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    max_tool_calls_per_day integer,
    CONSTRAINT ochna_agents_autonomy_valid CHECK ((autonomy_level = ANY (ARRAY['suggest'::text, 'draft'::text, 'edit'::text, 'publish'::text]))),
    CONSTRAINT ochna_agents_budgets_positive CHECK ((((max_runs_per_day IS NULL) OR (max_runs_per_day >= 0)) AND ((max_tokens_per_day IS NULL) OR (max_tokens_per_day >= 0)))),
    CONSTRAINT ochna_agents_name_not_blank CHECK ((btrim(name) <> ''::text)),
    CONSTRAINT ochna_agents_status_valid CHECK ((status = ANY (ARRAY['active'::text, 'paused'::text]))),
    CONSTRAINT ochna_agents_tool_calls_positive CHECK (((max_tool_calls_per_day IS NULL) OR (max_tool_calls_per_day >= 0)))
);
CREATE TABLE public.ochna_api_tokens (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id uuid NOT NULL,
    name text NOT NULL,
    token_hash bytea NOT NULL,
    prefix text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    expires_at timestamp with time zone,
    last_used_at timestamp with time zone,
    revoked_at timestamp with time zone,
    CONSTRAINT ochna_api_tokens_hash_len CHECK ((octet_length(token_hash) = 32))
);
CREATE TABLE public.ochna_audit_migrations (
    name text NOT NULL,
    applied_at timestamp with time zone DEFAULT now() NOT NULL,
    checksum text NOT NULL
);
CREATE TABLE public.ochna_auth_migrations (
    name text NOT NULL,
    applied_at timestamp with time zone DEFAULT now() NOT NULL,
    checksum text NOT NULL
);
CREATE TABLE public.ochna_change_ops (
    change_set_id uuid NOT NULL,
    seq integer NOT NULL,
    kind text NOT NULL,
    payload jsonb NOT NULL,
    inverse jsonb,
    class text NOT NULL,
    CONSTRAINT ochna_change_ops_class_check CHECK ((class = ANY (ARRAY['instant'::text, 'rewrite'::text, 'destructive'::text]))),
    CONSTRAINT ochna_change_ops_kind_check CHECK ((kind = ANY (ARRAY['schema'::text, 'item_create'::text, 'item_update'::text, 'item_delete'::text, 'item_restore'::text, 'permission'::text, 'publish'::text]))),
    CONSTRAINT ochna_change_ops_seq_check CHECK ((seq >= 0))
);
CREATE TABLE public.ochna_change_sets (
    id uuid NOT NULL,
    title text DEFAULT ''::text NOT NULL,
    reason text DEFAULT ''::text NOT NULL,
    status text NOT NULL,
    risk text NOT NULL,
    author_kind text NOT NULL,
    author_id uuid NOT NULL,
    on_behalf_of uuid,
    autonomy text,
    base_schema_version bigint NOT NULL,
    plan jsonb DEFAULT '{}'::jsonb NOT NULL,
    decision jsonb,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    decided_by uuid,
    decided_at timestamp with time zone,
    applied_at timestamp with time zone,
    undo_of uuid,
    error text,
    CONSTRAINT ochna_change_sets_author_kind_check CHECK ((author_kind = ANY (ARRAY['user'::text, 'api_token'::text, 'agent'::text]))),
    CONSTRAINT ochna_change_sets_autonomy_check CHECK ((autonomy = ANY (ARRAY['suggest'::text, 'draft'::text, 'edit'::text, 'publish'::text]))),
    CONSTRAINT ochna_change_sets_risk_check CHECK ((risk = ANY (ARRAY['instant'::text, 'rewrite'::text, 'destructive'::text]))),
    CONSTRAINT ochna_change_sets_status_check CHECK ((status = ANY (ARRAY['proposed'::text, 'approved'::text, 'applied'::text, 'rejected'::text, 'failed'::text, 'undone'::text, 'superseded'::text])))
);
CREATE TABLE public.ochna_changeset_migrations (
    name text NOT NULL,
    applied_at timestamp with time zone DEFAULT now() NOT NULL,
    checksum text NOT NULL
);
CREATE TABLE public.ochna_collections (
    id uuid NOT NULL,
    name text NOT NULL,
    table_name text NOT NULL,
    created_version bigint NOT NULL,
    updated_version bigint NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    mode text DEFAULT 'typed'::text NOT NULL,
    infer_attributes boolean DEFAULT false NOT NULL,
    max_attributes integer DEFAULT 256 NOT NULL,
    description text,
    agent_hint text,
    workflow text DEFAULT 'none'::text NOT NULL,
    CONSTRAINT ochna_collections_max_attributes_check CHECK (((max_attributes >= 1) AND (max_attributes <= 1000))),
    CONSTRAINT ochna_collections_mode_check CHECK ((mode = ANY (ARRAY['typed'::text, 'flex'::text]))),
    CONSTRAINT ochna_collections_workflow_valid CHECK ((workflow = ANY (ARRAY['none'::text, 'draft_publish'::text])))
);
CREATE TABLE public.ochna_fields (
    id uuid NOT NULL,
    collection_id uuid NOT NULL,
    name text NOT NULL,
    "position" integer NOT NULL,
    field_type text NOT NULL,
    nullable boolean DEFAULT true NOT NULL,
    is_unique boolean DEFAULT false NOT NULL,
    default_value jsonb,
    description text,
    agent_hint text
);
CREATE SEQUENCE public.ochna_item_draft_version_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
CREATE TABLE public.ochna_item_drafts (
    collection text NOT NULL,
    item_key uuid NOT NULL,
    version bigint DEFAULT nextval('public.ochna_item_draft_version_seq'::regclass) NOT NULL,
    patch jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    created_by uuid NOT NULL,
    created_kind text NOT NULL,
    updated_by uuid NOT NULL,
    updated_kind text NOT NULL,
    on_behalf_of uuid,
    CONSTRAINT ochna_item_drafts_patch_check CHECK ((jsonb_typeof(patch) = 'object'::text))
);
CREATE TABLE public.ochna_migrations (
    id bigint NOT NULL,
    version bigint NOT NULL,
    seq integer NOT NULL,
    operation text NOT NULL,
    class text NOT NULL,
    sql_text text NOT NULL,
    node_id text NOT NULL,
    applied_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ochna_migrations_class_check CHECK ((class = ANY (ARRAY['instant'::text, 'rewrite'::text, 'destructive'::text])))
);
CREATE SEQUENCE public.ochna_migrations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.ochna_migrations_id_seq OWNED BY public.ochna_migrations.id;
CREATE TABLE public.ochna_omni_attempts (
    id bigint NOT NULL,
    delivery_id uuid NOT NULL,
    attempt integer NOT NULL,
    node text NOT NULL,
    started_at timestamp with time zone DEFAULT now() NOT NULL,
    finished_at timestamp with time zone,
    outcome text NOT NULL,
    http_status integer,
    error_class text,
    message text
);
CREATE SEQUENCE public.ochna_omni_attempts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.ochna_omni_attempts_id_seq OWNED BY public.ochna_omni_attempts.id;
CREATE TABLE public.ochna_omni_channels (
    id uuid NOT NULL,
    kind text NOT NULL,
    name text NOT NULL,
    status text DEFAULT 'active'::text NOT NULL,
    config jsonb DEFAULT '{}'::jsonb NOT NULL,
    credentials text NOT NULL,
    account_label text,
    rate_per_minute integer NOT NULL,
    burst integer NOT NULL,
    bucket_tokens double precision NOT NULL,
    bucket_updated_at timestamp with time zone DEFAULT now() NOT NULL,
    backoff_until timestamp with time zone,
    consecutive_failures integer DEFAULT 0 NOT NULL,
    last_ok_at timestamp with time zone,
    last_error text,
    last_error_at timestamp with time zone,
    created_by jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ochna_omni_channels_burst_check CHECK ((burst > 0)),
    CONSTRAINT ochna_omni_channels_config_check CHECK ((jsonb_typeof(config) = 'object'::text)),
    CONSTRAINT ochna_omni_channels_kind_check CHECK ((kind = ANY (ARRAY['telegram'::text, 'facebook'::text, 'mastodon'::text]))),
    CONSTRAINT ochna_omni_channels_name_check CHECK (((btrim(name) <> ''::text) AND (length(name) <= 200))),
    CONSTRAINT ochna_omni_channels_rate_per_minute_check CHECK ((rate_per_minute > 0)),
    CONSTRAINT ochna_omni_channels_status_check CHECK ((status = ANY (ARRAY['active'::text, 'disabled'::text, 'credentials_invalid'::text])))
);
CREATE TABLE public.ochna_omni_deliveries (
    id uuid NOT NULL,
    post_id uuid NOT NULL,
    channel_id uuid NOT NULL,
    state text DEFAULT 'queued'::text NOT NULL,
    attempt integer DEFAULT 0 NOT NULL,
    failures integer DEFAULT 0 NOT NULL,
    max_attempts integer NOT NULL,
    next_attempt_at timestamp with time zone NOT NULL,
    deadline timestamp with time zone NOT NULL,
    locked_by text,
    locked_until timestamp with time zone,
    idempotency_key text NOT NULL,
    ambiguous boolean DEFAULT false NOT NULL,
    first_ambiguous_at timestamp with time zone,
    external_id text,
    external_url text,
    sent_at timestamp with time zone,
    unpublished_at timestamp with time zone,
    last_error_class text,
    last_error text,
    last_error_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ochna_omni_deliveries_state_check CHECK ((state = ANY (ARRAY['queued'::text, 'sending'::text, 'sent'::text, 'failed'::text, 'cancelled'::text])))
);
CREATE TABLE public.ochna_omni_migrations (
    name text NOT NULL,
    applied_at timestamp with time zone DEFAULT now() NOT NULL,
    checksum text NOT NULL
);
CREATE TABLE public.ochna_omni_posts (
    id uuid NOT NULL,
    title text,
    body text DEFAULT ''::text NOT NULL,
    link text,
    media jsonb DEFAULT '[]'::jsonb NOT NULL,
    channel_ids uuid[] NOT NULL,
    publish_at timestamp with time zone,
    source_collection text,
    source_item text,
    status text DEFAULT 'pending_approval'::text NOT NULL,
    decision_note text,
    approved_by jsonb,
    approved_at timestamp with time zone,
    created_by jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ochna_omni_posts_channel_ids_check CHECK ((cardinality(channel_ids) > 0)),
    CONSTRAINT ochna_omni_posts_check CHECK (((source_collection IS NULL) = (source_item IS NULL))),
    CONSTRAINT ochna_omni_posts_media_check CHECK ((jsonb_typeof(media) = 'array'::text)),
    CONSTRAINT ochna_omni_posts_status_check CHECK ((status = ANY (ARRAY['pending_approval'::text, 'approved'::text, 'rejected'::text, 'cancelled'::text])))
);
CREATE TABLE public.ochna_permissions (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    role_id uuid,
    collection text NOT NULL,
    action text NOT NULL,
    fields text[],
    filter jsonb,
    validation jsonb,
    presets jsonb,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT ochna_permissions_action_valid CHECK ((action = ANY (ARRAY['create'::text, 'read'::text, 'update'::text, 'delete'::text, 'publish'::text]))),
    CONSTRAINT ochna_permissions_collection_not_blank CHECK ((btrim(collection) <> ''::text)),
    CONSTRAINT ochna_permissions_filter_object CHECK (((filter IS NULL) OR (jsonb_typeof(filter) = 'object'::text)))
);
CREATE TABLE public.ochna_refresh_tokens (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    user_id uuid NOT NULL,
    token_hash bytea NOT NULL,
    family_id uuid NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    revoked_at timestamp with time zone,
    replaced_by uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    user_agent text,
    ip text,
    CONSTRAINT ochna_refresh_tokens_hash_len CHECK ((octet_length(token_hash) = 32))
);
CREATE TABLE public.ochna_relations (
    id uuid NOT NULL,
    name text NOT NULL,
    source_collection_id uuid NOT NULL,
    target_collection_id uuid NOT NULL,
    kind text NOT NULL,
    config jsonb DEFAULT '{}'::jsonb NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);
CREATE TABLE public.ochna_revisions (
    id bigint NOT NULL,
    activity_id bigint NOT NULL,
    collection text NOT NULL,
    item_key text NOT NULL,
    version integer NOT NULL,
    data jsonb,
    delta jsonb,
    CONSTRAINT ochna_revisions_version_check CHECK ((version > 0))
);
CREATE SEQUENCE public.ochna_revisions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.ochna_revisions_id_seq OWNED BY public.ochna_revisions.id;
CREATE TABLE public.ochna_roles (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    name text NOT NULL,
    description text DEFAULT ''::text NOT NULL,
    admin_access boolean DEFAULT false NOT NULL,
    app_access boolean DEFAULT true NOT NULL,
    is_system boolean DEFAULT false NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    approve_change_sets text DEFAULT 'none'::text NOT NULL,
    CONSTRAINT ochna_roles_approve_valid CHECK ((approve_change_sets = ANY (ARRAY['none'::text, 'instant'::text, 'rewrite'::text, 'destructive'::text]))),
    CONSTRAINT ochna_roles_name_not_blank CHECK ((btrim(name) <> ''::text))
);
CREATE TABLE public.ochna_schema_counter (
    singleton boolean DEFAULT true NOT NULL,
    version bigint NOT NULL,
    CONSTRAINT ochna_schema_counter_singleton_check CHECK (singleton)
);
CREATE TABLE public.ochna_schema_versions (
    version bigint NOT NULL,
    diff jsonb NOT NULL,
    node_id text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL
);
CREATE TABLE public.ochna_users (
    id uuid DEFAULT gen_random_uuid() NOT NULL,
    email text NOT NULL,
    password_hash text,
    first_name text,
    last_name text,
    status text DEFAULT 'active'::text NOT NULL,
    role_id uuid,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    last_login_at timestamp with time zone,
    CONSTRAINT ochna_users_email_lowercase CHECK ((email = lower(email))),
    CONSTRAINT ochna_users_email_not_blank CHECK ((btrim(email) <> ''::text)),
    CONSTRAINT ochna_users_status_valid CHECK ((status = ANY (ARRAY['active'::text, 'suspended'::text, 'invited'::text])))
);
ALTER TABLE ONLY public.ochna_activity ALTER COLUMN id SET DEFAULT nextval('public.ochna_activity_id_seq'::regclass);
ALTER TABLE ONLY public.ochna_migrations ALTER COLUMN id SET DEFAULT nextval('public.ochna_migrations_id_seq'::regclass);
ALTER TABLE ONLY public.ochna_omni_attempts ALTER COLUMN id SET DEFAULT nextval('public.ochna_omni_attempts_id_seq'::regclass);
ALTER TABLE ONLY public.ochna_revisions ALTER COLUMN id SET DEFAULT nextval('public.ochna_revisions_id_seq'::regclass);
INSERT INTO public._sqlx_migrations VALUES (1, 'registry', '2026-12-22 03:14:20.906595+00', true, '\x9481d5d1ef3fd78b1bd1b6642fcb9ca6dec87a181eb5cee042d9cbd5c89066d3b815daae377578e1029fe61ac0126a7a', 12001274);
INSERT INTO public._sqlx_migrations VALUES (2, 'collection mode', '2026-12-22 03:14:20.919191+00', true, '\x2508dd5918b82d3e3f52e8ec43b0cb23951644873a1f74f152386cae71927abbf013f104f9677422bd20d768921462cf', 2082206);
INSERT INTO public._sqlx_migrations VALUES (3, 'annotations', '2026-12-22 03:14:20.92146+00', true, '\xd78b33ea82e0ede49de80703ade9b7a91b89f815d956056b8e4a65722e7019ab9f0a29bec0cb278c121bcca2b7cdeb7f', 800998);
INSERT INTO public._sqlx_migrations VALUES (4, 'collection workflow', '2026-12-22 03:14:20.922517+00', true, '\x6af8d57ca948c6d88e71d23656749ef7c1b500c8600dc938df8a0421765de8cbf2b02ed8de80d9bfd0bbcac4ed950857', 1708727);
INSERT INTO public.c_article VALUES ('6dfa0088-8f14-4728-96e9-1c9d6b15e0f0', '2026-12-22 03:14:25.550872+00', '2026-12-22 03:14:25.550872+00', 'second', NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, 'second', NULL, NULL);
INSERT INTO public.c_article VALUES ('3896082d-7cc4-478e-be77-cc9c1c857eed', '2026-12-22 03:14:25.541032+00', '2026-12-22 03:14:26.20967+00', 'Ünï ''quoted'' \ text', 'changed', 7, 9007199254740993, 12.50, true, '2026-12-01 10:00:00+00', NULL, '{"a": [1, null, "x"]}', 'first', 'hidden', 'added');
INSERT INTO public.c_post VALUES ('1e857c21-9e75-4abf-8855-de4ceefdb229', '2026-12-22 03:14:25.556989+00', '2026-12-22 03:14:25.556989+00', 'only a draft', NULL, 'draft', NULL, NULL, NULL);
INSERT INTO public.c_post VALUES ('7709e2eb-c6b2-4b43-95bf-7ac868d397b1', '2026-12-22 03:14:25.562964+00', '2026-12-22 03:14:25.569155+00', 'live', NULL, 'published', '2026-12-22 03:14:25.568731+00', NULL, NULL);
INSERT INTO public.c_post VALUES ('e6bd428c-298a-417b-842d-08d5b286d054', '2026-12-22 03:14:25.590342+00', '2026-12-22 03:14:25.595651+00', 'later', NULL, 'draft', NULL, '2099-01-01 00:00:00+00', NULL);
INSERT INTO public.ochna_activity VALUES (1, '2026-12-22 03:14:25.459997+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'schema.apply', '$schema', 'article', NULL, '127.0.0.1', '{"class": "instant", "change": "create_collection", "operations": ["create_table", "add_index"], "schema_version": 1}');
INSERT INTO public.ochna_activity VALUES (2, '2026-12-22 03:14:25.486767+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'schema.apply', '$schema', 'post', NULL, '127.0.0.1', '{"class": "instant", "change": "create_collection", "operations": ["create_table", "add_index"], "schema_version": 2}');
INSERT INTO public.ochna_activity VALUES (3, '2026-12-22 03:14:25.509813+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'schema.apply', '$schema', 'note', NULL, '127.0.0.1', '{"class": "instant", "change": "create_collection", "operations": ["create_table"], "schema_version": 3}');
INSERT INTO public.ochna_activity VALUES (4, '2026-12-22 03:14:25.541032+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.create', 'article', '3896082d-7cc4-478e-be77-cc9c1c857eed', NULL, '127.0.0.1', '{"fields": ["author_id", "big", "body", "event_at", "featured", "meta", "price", "secret", "slug", "title", "views"]}');
INSERT INTO public.ochna_activity VALUES (5, '2026-12-22 03:14:25.550872+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.create', 'article', '6dfa0088-8f14-4728-96e9-1c9d6b15e0f0', NULL, '127.0.0.1', '{"fields": ["author_id", "big", "body", "event_at", "featured", "meta", "price", "secret", "slug", "title", "views"]}');
INSERT INTO public.ochna_activity VALUES (6, '2026-12-22 03:14:25.556989+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.create', 'post', '1e857c21-9e75-4abf-8855-de4ceefdb229', NULL, '127.0.0.1', '{"fields": ["body", "publish_at", "published_at", "status", "title", "unpublish_at"]}');
INSERT INTO public.ochna_activity VALUES (7, '2026-12-22 03:14:25.562964+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.create', 'post', '7709e2eb-c6b2-4b43-95bf-7ac868d397b1', NULL, '127.0.0.1', '{"fields": ["body", "publish_at", "published_at", "status", "title", "unpublish_at"]}');
INSERT INTO public.ochna_activity VALUES (8, '2026-12-22 03:14:25.569155+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.publish', 'post', '7709e2eb-c6b2-4b43-95bf-7ac868d397b1', NULL, '127.0.0.1', '{"fields": ["published_at", "status"], "status": "published", "publish_at": null, "published_at": "2026-12-22T03:14:25.568731Z", "unpublish_at": null}');
INSERT INTO public.ochna_activity VALUES (9, '2026-12-22 03:14:25.580135+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.draft', 'post', '7709e2eb-c6b2-4b43-95bf-7ac868d397b1', NULL, '127.0.0.1', '{"fields": ["title"], "status": "published", "publish_at": null, "published_at": "2026-12-22T03:14:25.568731Z", "unpublish_at": null, "draft_version": 1}');
INSERT INTO public.ochna_activity VALUES (10, '2026-12-22 03:14:25.590342+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.create', 'post', 'e6bd428c-298a-417b-842d-08d5b286d054', NULL, '127.0.0.1', '{"fields": ["body", "publish_at", "published_at", "status", "title", "unpublish_at"]}');
INSERT INTO public.ochna_activity VALUES (11, '2026-12-22 03:14:25.595651+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.schedule', 'post', 'e6bd428c-298a-417b-842d-08d5b286d054', NULL, '127.0.0.1', '{"fields": ["publish_at"], "status": "draft", "publish_at": "2099-01-01T00:00:00.000000Z", "published_at": null, "unpublish_at": null}');
INSERT INTO public.ochna_activity VALUES (12, '2026-12-22 03:14:25.612009+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.create', 'note', '3951455a-2909-41a2-a3e6-8b3359846f96', NULL, '127.0.0.1', '{"fields": ["meta", "stars", "title"]}');
INSERT INTO public.ochna_activity VALUES (14, '2026-12-22 03:14:26.17263+00', 'agent', '10b32dd6-439d-4163-8928-96526e8c707b', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', 'change_set.propose', '$change_sets', '687d192f-6b26-4b25-9a3d-28ce75d37ab9', '687d192f-6b26-4b25-9a3d-28ce75d37ab9', NULL, '{"ops": 1, "risk": "instant", "title": "pending", "status": "proposed", "undo_of": null, "decision": "needs_approval"}');
INSERT INTO public.ochna_activity VALUES (16, '2026-12-22 03:14:26.199114+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'change_set.propose', '$change_sets', '64e20016-9672-4dc1-9f9a-b27179e95c7f', '64e20016-9672-4dc1-9f9a-b27179e95c7f', NULL, '{"ops": 2, "risk": "instant", "title": "applied", "status": "proposed", "undo_of": null, "decision": "needs_approval"}');
INSERT INTO public.ochna_activity VALUES (17, '2026-12-22 03:14:26.20967+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'schema.apply', '$schema', 'article', '64e20016-9672-4dc1-9f9a-b27179e95c7f', NULL, '{"class": "instant", "change": "add_field", "operations": ["add_column"], "schema_version": 4}');
INSERT INTO public.ochna_activity VALUES (18, '2026-12-22 03:14:26.20967+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'item.update', 'article', '3896082d-7cc4-478e-be77-cc9c1c857eed', '64e20016-9672-4dc1-9f9a-b27179e95c7f', NULL, '{"fields": ["body", "summary"]}');
INSERT INTO public.ochna_activity VALUES (19, '2026-12-22 03:14:26.20967+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'change_set.approve', '$change_sets', '64e20016-9672-4dc1-9f9a-b27179e95c7f', '64e20016-9672-4dc1-9f9a-b27179e95c7f', '127.0.0.1', '{"risk": "instant", "title": "applied"}');
INSERT INTO public.ochna_activity VALUES (20, '2026-12-22 03:14:26.20967+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'change_set.apply', '$change_sets', '64e20016-9672-4dc1-9f9a-b27179e95c7f', '64e20016-9672-4dc1-9f9a-b27179e95c7f', NULL, '{"ops": 2, "auto": false, "risk": "instant", "title": "applied", "undo_of": null, "approved_by": "9fe0a512-a810-4401-b0a1-e5ba5ccea21a"}');
INSERT INTO public.ochna_activity VALUES (21, '2026-12-22 03:14:26.242316+00', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, 'omni.channel_create', 'ochna_omni_channels', '58d547d4-f2d5-403f-912b-7cc06dfbe6fc', NULL, '127.0.0.1', '{"kind": "telegram", "name": "News"}');
INSERT INTO public.ochna_agent_tokens VALUES ('d1b488fb-9197-42a0-b281-aa67fd038e21', '10b32dd6-439d-4163-8928-96526e8c707b', 'a', '\xe2cf98e2805e79bc54af9c1ff77be40d540247967e2258cc4410cf7296f0205d', 'mnGiUspO', '2026-12-22 03:14:26.154366+00', '2100-01-01 00:00:00+00', '2026-12-22 03:14:26.160513+00', NULL);
INSERT INTO public.ochna_agent_usage VALUES ('10b32dd6-439d-4163-8928-96526e8c707b', '2026-12-22', 1, 0, 0, 0);
INSERT INTO public.ochna_agents VALUES ('10b32dd6-439d-4163-8928-96526e8c707b', 'helper', '', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', 'active', 'suggest', 'cfe0e52b-b833-475a-8f12-061623055bf6', NULL, NULL, '2026-12-22 03:14:26.14949+00', '2026-12-22 03:14:26.14949+00', NULL);
INSERT INTO public.ochna_api_tokens VALUES ('424a762f-f50d-45f7-9afb-bd96a2e36faa', '45cd8e80-8bf8-468f-9e54-d84dea9915d6', 'ci', '\x2ebf4b03a921b7c376bf30640f91bba0dab9a6ef74b8787f9038716114d2a7bf', '2Ae3rIWN', '2026-12-22 03:14:26.138014+00', NULL, NULL, NULL);
INSERT INTO public.ochna_audit_migrations VALUES ('0001_activity_revisions', '2026-12-22 03:14:20.925724+00', 'b71a19668282d7a95d7cf40118fecc65c4b5291fd29dfaeb9e07159095ff303e');
INSERT INTO public.ochna_audit_migrations VALUES ('0002_item_drafts', '2026-12-22 03:14:20.925724+00', '755f5a4d5b75a508fe1da8cc29a55ab31f4485d8652bdf88684f1de0a188a02d');
INSERT INTO public.ochna_auth_migrations VALUES ('0001_roles_users', '2026-12-22 03:14:20.940821+00', 'eae28b727813e93c5292392cc6fe130851444ccc19be85d7c624d25aaa8b1b4f');
INSERT INTO public.ochna_auth_migrations VALUES ('0002_permissions', '2026-12-22 03:14:20.940821+00', '94a1f1863c01e34d007e4ff96f57b54b3829d34f77138c0a4cd02c1f88e2900a');
INSERT INTO public.ochna_auth_migrations VALUES ('0003_tokens', '2026-12-22 03:14:20.940821+00', '6529bd3ad1d46e8f90005a806fd7c3f3017eb856d224a35bd2f827554bf2986a');
INSERT INTO public.ochna_auth_migrations VALUES ('0004_agents', '2026-12-22 03:14:20.940821+00', '8f68b04e7dd09d54636cecf35247a6835d0e07f3c45e67538af9226ba930a7af');
INSERT INTO public.ochna_auth_migrations VALUES ('0005_publish_action', '2026-12-22 03:14:20.940821+00', '4d685dfb54355b90fc65a61cfa824b465f9e9e0d365df1b88f35ae8af0f27404');
INSERT INTO public.ochna_auth_migrations VALUES ('0006_approvers_and_budgets', '2026-12-22 03:14:20.940821+00', 'dc13723232b42474ced11b916ccd02563ae7de65f60640c0dbf243db20f6045a');
INSERT INTO public.ochna_change_ops VALUES ('687d192f-6b26-4b25-9a3d-28ce75d37ab9', 0, 'item_update', '{"key": "3896082d-7cc4-478e-be77-cc9c1c857eed", "data": {"views": 8}, "kind": "item_update", "collection": "article"}', NULL, 'instant');
INSERT INTO public.ochna_change_ops VALUES ('64e20016-9672-4dc1-9f9a-b27179e95c7f', 0, 'schema', '{"kind": "schema", "field": {"name": "summary", "type": "text", "unique": false, "default": null, "nullable": true}, "action": "add_field", "collection": "article"}', '[{"kind": "schema", "field": "summary", "action": "drop_field", "collection": "article"}]', 'instant');
INSERT INTO public.ochna_change_ops VALUES ('64e20016-9672-4dc1-9f9a-b27179e95c7f', 1, 'item_update', '{"key": "3896082d-7cc4-478e-be77-cc9c1c857eed", "data": {"body": "changed", "summary": "added"}, "kind": "item_update", "collection": "article"}', '[{"key": "3896082d-7cc4-478e-be77-cc9c1c857eed", "data": {"body": "line 1\nline 2", "summary": null}, "kind": "item_update", "collection": "article"}]', 'instant');
INSERT INTO public.ochna_change_sets VALUES ('687d192f-6b26-4b25-9a3d-28ce75d37ab9', 'pending', '', 'proposed', 'instant', 'agent', '10b32dd6-439d-4163-8928-96526e8c707b', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', 'suggest', 3, '{"ops": [{"seq": 0, "kind": "item_update", "class": "instant", "summary": "update item 3896082d-7cc4-478e-be77-cc9c1c857eed of ''article'': views", "permission": {"allowed": true}, "reversible": true, "affected_rows": 1}], "risk": "instant", "valid": true, "permitted": true, "planned_at": "2026-12-22T03:14:26.172348852Z", "requires_human": false, "base_schema_version": 3}', '{"outcome": "needs_approval", "reasons": ["autonomy level ''suggest'': nothing applies on its own"]}', '2026-12-22 03:14:26.17263+00', NULL, NULL, NULL, NULL, NULL);
INSERT INTO public.ochna_change_sets VALUES ('64e20016-9672-4dc1-9f9a-b27179e95c7f', 'applied', '', 'applied', 'instant', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', NULL, NULL, 3, '{"ops": [{"seq": 0, "kind": "schema", "class": "instant", "steps": [{"sql": ["ALTER TABLE \"c_article\" ADD COLUMN \"summary\" text"], "kind": "add_column", "class": "instant", "description": "add column c_article.summary (text)"}], "summary": "add field ''summary'' (text) to ''article''", "permission": {"allowed": true}, "reversible": true, "affected_rows": 2}, {"seq": 1, "kind": "item_update", "class": "instant", "summary": "update item 3896082d-7cc4-478e-be77-cc9c1c857eed of ''article'': body, summary", "permission": {"allowed": true}, "reversible": true, "affected_rows": 1}], "risk": "instant", "valid": true, "permitted": true, "planned_at": "2026-12-22T03:14:26.198934664Z", "requires_human": false, "base_schema_version": 3}', '{"outcome": "needs_approval", "reasons": ["the author has no autonomy level: a person approves"]}', '2026-12-22 03:14:26.199114+00', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', '2026-12-22 03:14:26.20967+00', '2026-12-22 03:14:26.20967+00', NULL, NULL);
INSERT INTO public.ochna_changeset_migrations VALUES ('0001_change_sets', '2026-12-22 03:14:21.453555+00', '8fa6f60f704d26bf05d4e3f06bc9593c2a1c054f653d98361a1bf2f4abb0d28d');
INSERT INTO public.ochna_collections VALUES ('3af9e07f-e214-43aa-99fd-8f82dc800000', 'post', 'c_post', 2, 2, '2026-12-22 03:14:25.486767+00', 'typed', false, 256, NULL, NULL, 'draft_publish');
INSERT INTO public.ochna_collections VALUES ('0ecf94eb-6b97-41c6-bfa3-b00a829f667d', 'note', 'c_note', 3, 3, '2026-12-22 03:14:25.509813+00', 'flex', false, 256, NULL, NULL, 'none');
INSERT INTO public.ochna_collections VALUES ('9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'article', 'c_article', 1, 4, '2026-12-22 03:14:25.459997+00', 'typed', false, 256, NULL, NULL, 'none');
INSERT INTO public.ochna_fields VALUES ('9a56b270-e3b8-4f8a-92b6-cfa4a21dc383', '3af9e07f-e214-43aa-99fd-8f82dc800000', 'title', 0, 'string', false, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('8092d384-87ff-48e4-8c15-01dc7d9a436e', '3af9e07f-e214-43aa-99fd-8f82dc800000', 'body', 1, 'text', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('5021bc16-d34c-438a-87e9-9205e6233cf4', '3af9e07f-e214-43aa-99fd-8f82dc800000', 'status', 2, 'string', false, false, '"draft"', 'Workflow status: draft, published or archived. Changed only by publish, unpublish and the scheduler.', 'Read-only. New items are drafts; only items with status ''published'' are visible to the public.');
INSERT INTO public.ochna_fields VALUES ('904f6f1b-32f5-4913-9ac5-c4930f222dee', '3af9e07f-e214-43aa-99fd-8f82dc800000', 'published_at', 3, 'timestamp', true, false, NULL, 'When the item last became published (null if it never was, or was published before the workflow was enabled).', NULL);
INSERT INTO public.ochna_fields VALUES ('e47f8a34-0573-41be-af59-106b1c930011', '3af9e07f-e214-43aa-99fd-8f82dc800000', 'publish_at', 4, 'timestamp', true, false, NULL, 'When the item is scheduled to be published; cleared once it happens.', NULL);
INSERT INTO public.ochna_fields VALUES ('c2606e18-fbb6-46ea-b175-59abf035cda5', '3af9e07f-e214-43aa-99fd-8f82dc800000', 'unpublish_at', 5, 'timestamp', true, false, NULL, 'When the item is scheduled to be unpublished; cleared once it happens.', NULL);
INSERT INTO public.ochna_fields VALUES ('a6c0b710-a368-4cf5-85e2-dc261ca9387b', '0ecf94eb-6b97-41c6-bfa3-b00a829f667d', 'title', 0, 'string', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('e493d32f-87b1-4540-80e7-69c79a2de081', '0ecf94eb-6b97-41c6-bfa3-b00a829f667d', 'stars', 1, 'integer', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('2f44f2f0-7c1f-4934-9227-859a0b1664ac', '0ecf94eb-6b97-41c6-bfa3-b00a829f667d', 'meta', 2, 'json', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('fdcd315c-0d1c-47df-8065-53fa3be8dc2d', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'title', 0, 'string', false, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('67e09f55-0e82-4510-92c0-ef3f563e901e', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'body', 1, 'text', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('a4d12d5f-19a5-4ac4-b1c3-b0e7e2d98dc9', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'views', 2, 'integer', true, false, '0', NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('5ca5fb37-10e4-4c05-9cf9-c424814e4a88', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'big', 3, 'bigint', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('ba5b452b-ed24-4667-a07c-0eb80962d9bf', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'price', 4, 'decimal', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('d4c3ad69-3445-4466-9699-33f5e79a7968', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'featured', 5, 'boolean', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('a4b153ae-8383-482f-a6f6-825d4cc62b14', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'event_at', 6, 'timestamp', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('2e4dda14-df31-4729-bb71-18665edd96c3', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'author_id', 7, 'uuid', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('8719ad30-a102-4214-bb52-5a276d6b1955', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'meta', 8, 'json', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('6257e19a-64d5-45f4-b4a7-5bef565db749', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'slug', 9, 'string', true, true, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('40bdc967-29ba-4abf-b1bf-da4f0100222e', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'secret', 10, 'string', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_fields VALUES ('1b2d636a-963b-44b4-8861-677fc1d4f56a', '9ad5faf7-d654-4f5d-b11a-181c6029d9aa', 'summary', 11, 'text', true, false, NULL, NULL, NULL);
INSERT INTO public.ochna_item_drafts VALUES ('post', '7709e2eb-c6b2-4b43-95bf-7ac868d397b1', 1, '{"title": "pending"}', '2026-12-22 03:14:25.580135+00', '2026-12-22 03:14:25.580135+00', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', 'user', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', 'user', NULL);
INSERT INTO public.ochna_migrations VALUES (1, 1, 0, 'create_table', 'instant', 'CREATE TABLE "c_article" ( "id" uuid NOT NULL DEFAULT (gen_random_uuid()) PRIMARY KEY, "created_at" timestamptz NOT NULL DEFAULT (now()), "updated_at" timestamptz NOT NULL DEFAULT (now()), "title" varchar(255) NOT NULL, "body" text, "views" integer DEFAULT (0), "big" bigint, "price" numeric, "featured" bool, "event_at" timestamptz, "author_id" uuid, "meta" jsonb, "slug" varchar(255), "secret" varchar(255) )', 'node-608cd791', '2026-12-22 03:14:25.459997+00');
INSERT INTO public.ochna_migrations VALUES (2, 1, 1, 'add_index', 'instant', 'CREATE UNIQUE INDEX "c_article_slug_key" ON "c_article" ("slug")', 'node-608cd791', '2026-12-22 03:14:25.459997+00');
INSERT INTO public.ochna_migrations VALUES (3, 2, 0, 'create_table', 'instant', 'CREATE TABLE "c_post" ( "id" uuid NOT NULL DEFAULT (gen_random_uuid()) PRIMARY KEY, "created_at" timestamptz NOT NULL DEFAULT (now()), "updated_at" timestamptz NOT NULL DEFAULT (now()), "title" varchar(255) NOT NULL, "body" text, "status" varchar(255) NOT NULL DEFAULT (''draft''), "published_at" timestamptz, "publish_at" timestamptz, "unpublish_at" timestamptz )', 'node-608cd791', '2026-12-22 03:14:25.486767+00');
INSERT INTO public.ochna_migrations VALUES (4, 2, 1, 'add_index', 'instant', 'CREATE INDEX "c_post_status_key" ON "c_post" ("status")', 'node-608cd791', '2026-12-22 03:14:25.486767+00');
INSERT INTO public.ochna_migrations VALUES (6, 4, 0, 'add_column', 'instant', 'ALTER TABLE "c_article" ADD COLUMN "summary" text', 'node-608cd791', '2026-12-22 03:14:26.20967+00');
INSERT INTO public.ochna_omni_channels VALUES ('58d547d4-f2d5-403f-912b-7cc06dfbe6fc', 'telegram', 'News', 'active', '{"chat_id": "-1001234"}', 'ov1.22636a4e.wkm1tNQAP9HVUJ5BezcvFZocakToleBRLG0fcUnNLE8ukB-Pgkva5Pxd2n_ZcLjfraHqU6KcmHEc31k3C6AEBkVjcSoHzStkJ3gV_A', '@mock_bot -> News', 20, 1, 1, '2026-12-22 03:14:26.242316+00', NULL, 0, '2026-12-22 03:14:26.242316+00', NULL, NULL, '{"id": "9fe0a512-a810-4401-b0a1-e5ba5ccea21a", "kind": "user", "on_behalf_of": null}', '2026-12-22 03:14:26.242316+00', '2026-12-22 03:14:26.242316+00');
INSERT INTO public.ochna_omni_migrations VALUES ('0001_omni', '2026-12-22 03:14:22.017994+00', 'd0698073258bd6c1a3ce83c53d884337e972901a9a380b0774ca237e858404f8');
INSERT INTO public.ochna_permissions VALUES ('40d87807-2415-4a58-91ba-1a780a73ed72', '98ae47bc-3b89-4781-ab68-f00b8291d26c', 'article', 'read', '{title,slug,views}', '{"featured": true}', NULL, NULL, '2026-12-22 03:14:25.619572+00');
INSERT INTO public.ochna_permissions VALUES ('d937cd2d-3556-4c28-9e2c-b76ec0a277d2', '98ae47bc-3b89-4781-ab68-f00b8291d26c', 'post', 'read', NULL, NULL, NULL, NULL, '2026-12-22 03:14:25.619572+00');
INSERT INTO public.ochna_permissions VALUES ('349c6540-5d2b-4cc9-9e24-57dd73ea1d98', '98ae47bc-3b89-4781-ab68-f00b8291d26c', 'post', 'update', NULL, NULL, NULL, NULL, '2026-12-22 03:14:25.619572+00');
INSERT INTO public.ochna_permissions VALUES ('b6cd7a55-bc5b-4379-ba54-16c23000e8e7', '98ae47bc-3b89-4781-ab68-f00b8291d26c', 'note', 'read', NULL, NULL, NULL, NULL, '2026-12-22 03:14:25.619572+00');
INSERT INTO public.ochna_permissions VALUES ('68187c50-ae24-493e-b7f5-10be244de0dd', NULL, 'post', 'read', NULL, NULL, NULL, NULL, '2026-12-22 03:14:25.626575+00');
INSERT INTO public.ochna_permissions VALUES ('84876a46-5340-4345-8a5c-4eb8a9f7d43d', 'cfe0e52b-b833-475a-8f12-061623055bf6', 'article', 'read', NULL, NULL, NULL, NULL, '2026-12-22 03:14:26.144024+00');
INSERT INTO public.ochna_permissions VALUES ('a34d0e5d-5980-4283-ad3f-ad0d7298791b', 'cfe0e52b-b833-475a-8f12-061623055bf6', 'article', 'update', NULL, NULL, NULL, NULL, '2026-12-22 03:14:26.144024+00');
INSERT INTO public.ochna_refresh_tokens VALUES ('f44ee3f8-1362-4a11-a4d0-511079c120e2', '9fe0a512-a810-4401-b0a1-e5ba5ccea21a', '\x8f73c14e37d60ae93002b6a2228a27978df1560491c4959f87420eb03b94343f', 'a72d77f6-0a30-4454-adc3-1c1aa375be31', '2027-01-21 03:14:25.451861+00', NULL, NULL, '2026-12-22 03:14:25.451861+00', 'Python-urllib/3.13', '127.0.0.1');
INSERT INTO public.ochna_revisions VALUES (1, 1, '$schema', 'article', 1, '{"id": "9ad5faf7-d654-4f5d-b11a-181c6029d9aa", "mode": "typed", "name": "article", "fields": [{"id": "fdcd315c-0d1c-47df-8065-53fa3be8dc2d", "name": "title", "type": "string", "unique": false, "default": null, "nullable": false}, {"id": "67e09f55-0e82-4510-92c0-ef3f563e901e", "name": "body", "type": "text", "unique": false, "default": null, "nullable": true}, {"id": "a4d12d5f-19a5-4ac4-b1c3-b0e7e2d98dc9", "name": "views", "type": "integer", "unique": false, "default": 0, "nullable": true}, {"id": "5ca5fb37-10e4-4c05-9cf9-c424814e4a88", "name": "big", "type": "bigint", "unique": false, "default": null, "nullable": true}, {"id": "ba5b452b-ed24-4667-a07c-0eb80962d9bf", "name": "price", "type": "decimal", "unique": false, "default": null, "nullable": true}, {"id": "d4c3ad69-3445-4466-9699-33f5e79a7968", "name": "featured", "type": "boolean", "unique": false, "default": null, "nullable": true}, {"id": "a4b153ae-8383-482f-a6f6-825d4cc62b14", "name": "event_at", "type": "timestamp", "unique": false, "default": null, "nullable": true}, {"id": "2e4dda14-df31-4729-bb71-18665edd96c3", "name": "author_id", "type": "uuid", "unique": false, "default": null, "nullable": true}, {"id": "8719ad30-a102-4214-bb52-5a276d6b1955", "name": "meta", "type": "json", "unique": false, "default": null, "nullable": true}, {"id": "6257e19a-64d5-45f4-b4a7-5bef565db749", "name": "slug", "type": "string", "unique": true, "default": null, "nullable": true}, {"id": "40bdc967-29ba-4abf-b1bf-da4f0100222e", "name": "secret", "type": "string", "unique": false, "default": null, "nullable": true}]}', '{"change": "create_collection", "operations": [{"kind": "create_table", "class": "instant", "description": "create table c_article with 11 field(s)"}, {"kind": "add_index", "class": "instant", "description": "add unique index on c_article.slug"}]}');
INSERT INTO public.ochna_revisions VALUES (2, 2, '$schema', 'post', 1, '{"id": "3af9e07f-e214-43aa-99fd-8f82dc800000", "mode": "typed", "name": "post", "fields": [{"id": "9a56b270-e3b8-4f8a-92b6-cfa4a21dc383", "name": "title", "type": "string", "unique": false, "default": null, "nullable": false}, {"id": "8092d384-87ff-48e4-8c15-01dc7d9a436e", "name": "body", "type": "text", "unique": false, "default": null, "nullable": true}, {"id": "5021bc16-d34c-438a-87e9-9205e6233cf4", "name": "status", "type": "string", "unique": false, "default": "draft", "nullable": false, "agent_hint": "Read-only. New items are drafts; only items with status ''published'' are visible to the public.", "description": "Workflow status: draft, published or archived. Changed only by publish, unpublish and the scheduler."}, {"id": "904f6f1b-32f5-4913-9ac5-c4930f222dee", "name": "published_at", "type": "timestamp", "unique": false, "default": null, "nullable": true, "description": "When the item last became published (null if it never was, or was published before the workflow was enabled)."}, {"id": "e47f8a34-0573-41be-af59-106b1c930011", "name": "publish_at", "type": "timestamp", "unique": false, "default": null, "nullable": true, "description": "When the item is scheduled to be published; cleared once it happens."}, {"id": "c2606e18-fbb6-46ea-b175-59abf035cda5", "name": "unpublish_at", "type": "timestamp", "unique": false, "default": null, "nullable": true, "description": "When the item is scheduled to be unpublished; cleared once it happens."}], "workflow": "draft_publish"}', '{"change": "create_collection", "operations": [{"kind": "create_table", "class": "instant", "description": "create table c_post with 6 field(s)"}, {"kind": "add_index", "class": "instant", "description": "add index on c_post.status"}]}');
INSERT INTO public.ochna_revisions VALUES (3, 3, '$schema', 'note', 1, '{"id": "0ecf94eb-6b97-41c6-bfa3-b00a829f667d", "mode": "flex", "name": "note", "fields": [{"id": "a6c0b710-a368-4cf5-85e2-dc261ca9387b", "name": "title", "type": "string", "unique": false, "default": null, "nullable": true}, {"id": "e493d32f-87b1-4540-80e7-69c79a2de081", "name": "stars", "type": "integer", "unique": false, "default": null, "nullable": true}, {"id": "2f44f2f0-7c1f-4934-9227-859a0b1664ac", "name": "meta", "type": "json", "unique": false, "default": null, "nullable": true}], "max_attributes": 256, "infer_attributes": false}', '{"change": "create_collection", "operations": [{"kind": "create_table", "class": "instant", "description": "flex, no DDL: create table c_note with 3 field(s)"}]}');
INSERT INTO public.ochna_revisions VALUES (4, 4, 'article', '3896082d-7cc4-478e-be77-cc9c1c857eed', 1, '{"id": "3896082d-7cc4-478e-be77-cc9c1c857eed", "big": 9007199254740993, "body": "line 1\nline 2", "meta": {"a": [1, null, "x"]}, "slug": "first", "price": "12.50", "title": "Ünï ''quoted'' \\ text", "views": 7, "secret": "hidden", "event_at": "2026-12-01T10:00:00.000000Z", "featured": true, "author_id": null, "created_at": "2026-12-22T03:14:25.541032Z", "updated_at": "2026-12-22T03:14:25.541032Z"}', '{"big": 9007199254740993, "body": "line 1\nline 2", "meta": {"a": [1, null, "x"]}, "slug": "first", "price": "12.50", "title": "Ünï ''quoted'' \\ text", "views": 7, "secret": "hidden", "event_at": "2026-12-01T10:00:00.000000Z", "featured": true, "author_id": null}');
INSERT INTO public.ochna_revisions VALUES (5, 5, 'article', '6dfa0088-8f14-4728-96e9-1c9d6b15e0f0', 1, '{"id": "6dfa0088-8f14-4728-96e9-1c9d6b15e0f0", "big": null, "body": null, "meta": null, "slug": "second", "price": null, "title": "second", "views": 0, "secret": null, "event_at": null, "featured": null, "author_id": null, "created_at": "2026-12-22T03:14:25.550872Z", "updated_at": "2026-12-22T03:14:25.550872Z"}', '{"big": null, "body": null, "meta": null, "slug": "second", "price": null, "title": "second", "views": 0, "secret": null, "event_at": null, "featured": null, "author_id": null}');
INSERT INTO public.ochna_revisions VALUES (6, 6, 'post', '1e857c21-9e75-4abf-8855-de4ceefdb229', 1, '{"id": "1e857c21-9e75-4abf-8855-de4ceefdb229", "body": null, "title": "only a draft", "status": "draft", "created_at": "2026-12-22T03:14:25.556989Z", "publish_at": null, "updated_at": "2026-12-22T03:14:25.556989Z", "published_at": null, "unpublish_at": null}', '{"body": null, "title": "only a draft", "status": "draft", "publish_at": null, "published_at": null, "unpublish_at": null}');
INSERT INTO public.ochna_revisions VALUES (7, 7, 'post', '7709e2eb-c6b2-4b43-95bf-7ac868d397b1', 1, '{"id": "7709e2eb-c6b2-4b43-95bf-7ac868d397b1", "body": null, "title": "live", "status": "draft", "created_at": "2026-12-22T03:14:25.562964Z", "publish_at": null, "updated_at": "2026-12-22T03:14:25.562964Z", "published_at": null, "unpublish_at": null}', '{"body": null, "title": "live", "status": "draft", "publish_at": null, "published_at": null, "unpublish_at": null}');
INSERT INTO public.ochna_revisions VALUES (8, 8, 'post', '7709e2eb-c6b2-4b43-95bf-7ac868d397b1', 2, '{"id": "7709e2eb-c6b2-4b43-95bf-7ac868d397b1", "body": null, "title": "live", "status": "published", "created_at": "2026-12-22T03:14:25.562964Z", "publish_at": null, "updated_at": "2026-12-22T03:14:25.569155Z", "published_at": "2026-12-22T03:14:25.568731Z", "unpublish_at": null}', '{"status": "published", "published_at": "2026-12-22T03:14:25.568731Z"}');
INSERT INTO public.ochna_revisions VALUES (9, 9, 'post', '7709e2eb-c6b2-4b43-95bf-7ac868d397b1', 3, '{"id": "7709e2eb-c6b2-4b43-95bf-7ac868d397b1", "body": null, "title": "pending", "status": "published", "created_at": "2026-12-22T03:14:25.562964Z", "publish_at": null, "updated_at": "2026-12-22T03:14:25.580135Z", "published_at": "2026-12-22T03:14:25.568731Z", "unpublish_at": null}', '{"title": "pending"}');
INSERT INTO public.ochna_revisions VALUES (10, 10, 'post', 'e6bd428c-298a-417b-842d-08d5b286d054', 1, '{"id": "e6bd428c-298a-417b-842d-08d5b286d054", "body": null, "title": "later", "status": "draft", "created_at": "2026-12-22T03:14:25.590342Z", "publish_at": null, "updated_at": "2026-12-22T03:14:25.590342Z", "published_at": null, "unpublish_at": null}', '{"body": null, "title": "later", "status": "draft", "publish_at": null, "published_at": null, "unpublish_at": null}');
INSERT INTO public.ochna_revisions VALUES (12, 12, 'note', '3951455a-2909-41a2-a3e6-8b3359846f96', 1, '{"id": "3951455a-2909-41a2-a3e6-8b3359846f96", "meta": {"k": 1}, "stars": 5, "title": "flexible", "created_at": "2026-12-22T03:14:25.603191Z", "updated_at": "2026-12-22T03:14:25.603191Z"}', '{"meta": {"k": 1}, "stars": 5, "title": "flexible"}');
INSERT INTO public.ochna_revisions VALUES (15, 17, '$schema', 'article', 2, '{"id": "9ad5faf7-d654-4f5d-b11a-181c6029d9aa", "mode": "typed", "name": "article", "fields": [{"id": "fdcd315c-0d1c-47df-8065-53fa3be8dc2d", "name": "title", "type": "string", "unique": false, "default": null, "nullable": false}, {"id": "67e09f55-0e82-4510-92c0-ef3f563e901e", "name": "body", "type": "text", "unique": false, "default": null, "nullable": true}, {"id": "a4d12d5f-19a5-4ac4-b1c3-b0e7e2d98dc9", "name": "views", "type": "integer", "unique": false, "default": 0, "nullable": true}, {"id": "5ca5fb37-10e4-4c05-9cf9-c424814e4a88", "name": "big", "type": "bigint", "unique": false, "default": null, "nullable": true}, {"id": "ba5b452b-ed24-4667-a07c-0eb80962d9bf", "name": "price", "type": "decimal", "unique": false, "default": null, "nullable": true}, {"id": "d4c3ad69-3445-4466-9699-33f5e79a7968", "name": "featured", "type": "boolean", "unique": false, "default": null, "nullable": true}, {"id": "a4b153ae-8383-482f-a6f6-825d4cc62b14", "name": "event_at", "type": "timestamp", "unique": false, "default": null, "nullable": true}, {"id": "2e4dda14-df31-4729-bb71-18665edd96c3", "name": "author_id", "type": "uuid", "unique": false, "default": null, "nullable": true}, {"id": "8719ad30-a102-4214-bb52-5a276d6b1955", "name": "meta", "type": "json", "unique": false, "default": null, "nullable": true}, {"id": "6257e19a-64d5-45f4-b4a7-5bef565db749", "name": "slug", "type": "string", "unique": true, "default": null, "nullable": true}, {"id": "40bdc967-29ba-4abf-b1bf-da4f0100222e", "name": "secret", "type": "string", "unique": false, "default": null, "nullable": true}, {"id": "1b2d636a-963b-44b4-8861-677fc1d4f56a", "name": "summary", "type": "text", "unique": false, "default": null, "nullable": true}]}', '{"change": "add_field", "operations": [{"kind": "add_column", "class": "instant", "description": "add column c_article.summary (text)"}]}');
INSERT INTO public.ochna_revisions VALUES (16, 18, 'article', '3896082d-7cc4-478e-be77-cc9c1c857eed', 2, '{"id": "3896082d-7cc4-478e-be77-cc9c1c857eed", "big": 9007199254740993, "body": "changed", "meta": {"a": [1, null, "x"]}, "slug": "first", "price": "12.50", "title": "Ünï ''quoted'' \\ text", "views": 7, "secret": "hidden", "summary": "added", "event_at": "2026-12-01T10:00:00.000000Z", "featured": true, "author_id": null, "created_at": "2026-12-22T03:14:25.541032Z", "updated_at": "2026-12-22T03:14:26.209670Z"}', '{"body": "changed", "summary": "added"}');
INSERT INTO public.ochna_revisions VALUES (11, 11, 'post', 'e6bd428c-298a-417b-842d-08d5b286d054', 2, '{"id": "e6bd428c-298a-417b-842d-08d5b286d054", "body": null, "title": "later", "status": "draft", "created_at": "2026-12-22T03:14:25.590342Z", "publish_at": "2099-01-01T00:00:00.000000Z", "updated_at": "2026-12-22T03:14:25.595651Z", "published_at": null, "unpublish_at": null}', '{"publish_at": "2099-01-01T00:00:00.000000Z"}');
INSERT INTO public.ochna_roles VALUES ('d6a13102-5916-4887-adf2-25fff2560411', 'Administrator', 'Built-in administrator role', true, true, true, '2026-12-22 03:14:21.971807+00', '2026-12-22 03:14:21.971807+00', 'none');
INSERT INTO public.ochna_roles VALUES ('98ae47bc-3b89-4781-ab68-f00b8291d26c', 'Editor', '', false, true, false, '2026-12-22 03:14:25.616774+00', '2026-12-22 03:14:25.616774+00', 'none');
INSERT INTO public.ochna_roles VALUES ('cfe0e52b-b833-475a-8f12-061623055bf6', 'Helper', '', false, false, false, '2026-12-22 03:14:26.141559+00', '2026-12-22 03:14:26.141559+00', 'none');
INSERT INTO public.ochna_schema_counter VALUES (true, 4);
INSERT INTO public.ochna_schema_versions VALUES (1, '{"change": "create_collection", "collection": "article", "operations": [{"kind": "create_table", "class": "instant", "table": "c_article", "columns": [{"id": "fdcd315c-0d1c-47df-8065-53fa3be8dc2d", "name": "title", "type": "string", "unique": false, "default": null, "nullable": false}, {"id": "67e09f55-0e82-4510-92c0-ef3f563e901e", "name": "body", "type": "text", "unique": false, "default": null, "nullable": true}, {"id": "a4d12d5f-19a5-4ac4-b1c3-b0e7e2d98dc9", "name": "views", "type": "integer", "unique": false, "default": 0, "nullable": true}, {"id": "5ca5fb37-10e4-4c05-9cf9-c424814e4a88", "name": "big", "type": "bigint", "unique": false, "default": null, "nullable": true}, {"id": "ba5b452b-ed24-4667-a07c-0eb80962d9bf", "name": "price", "type": "decimal", "unique": false, "default": null, "nullable": true}, {"id": "d4c3ad69-3445-4466-9699-33f5e79a7968", "name": "featured", "type": "boolean", "unique": false, "default": null, "nullable": true}, {"id": "a4b153ae-8383-482f-a6f6-825d4cc62b14", "name": "event_at", "type": "timestamp", "unique": false, "default": null, "nullable": true}, {"id": "2e4dda14-df31-4729-bb71-18665edd96c3", "name": "author_id", "type": "uuid", "unique": false, "default": null, "nullable": true}, {"id": "8719ad30-a102-4214-bb52-5a276d6b1955", "name": "meta", "type": "json", "unique": false, "default": null, "nullable": true}, {"id": "6257e19a-64d5-45f4-b4a7-5bef565db749", "name": "slug", "type": "string", "unique": true, "default": null, "nullable": true}, {"id": "40bdc967-29ba-4abf-b1bf-da4f0100222e", "name": "secret", "type": "string", "unique": false, "default": null, "nullable": true}]}, {"kind": "add_index", "class": "instant", "table": "c_article", "column": "slug", "unique": true}]}', 'node-608cd791', '2026-12-22 03:14:25.459997+00');
INSERT INTO public.ochna_schema_versions VALUES (2, '{"change": "create_collection", "collection": "post", "operations": [{"kind": "create_table", "class": "instant", "table": "c_post", "columns": [{"id": "9a56b270-e3b8-4f8a-92b6-cfa4a21dc383", "name": "title", "type": "string", "unique": false, "default": null, "nullable": false}, {"id": "8092d384-87ff-48e4-8c15-01dc7d9a436e", "name": "body", "type": "text", "unique": false, "default": null, "nullable": true}, {"id": "5021bc16-d34c-438a-87e9-9205e6233cf4", "name": "status", "type": "string", "unique": false, "default": "draft", "nullable": false, "agent_hint": "Read-only. New items are drafts; only items with status ''published'' are visible to the public.", "description": "Workflow status: draft, published or archived. Changed only by publish, unpublish and the scheduler."}, {"id": "904f6f1b-32f5-4913-9ac5-c4930f222dee", "name": "published_at", "type": "timestamp", "unique": false, "default": null, "nullable": true, "description": "When the item last became published (null if it never was, or was published before the workflow was enabled)."}, {"id": "e47f8a34-0573-41be-af59-106b1c930011", "name": "publish_at", "type": "timestamp", "unique": false, "default": null, "nullable": true, "description": "When the item is scheduled to be published; cleared once it happens."}, {"id": "c2606e18-fbb6-46ea-b175-59abf035cda5", "name": "unpublish_at", "type": "timestamp", "unique": false, "default": null, "nullable": true, "description": "When the item is scheduled to be unpublished; cleared once it happens."}]}, {"kind": "add_index", "class": "instant", "table": "c_post", "column": "status", "unique": false}]}', 'node-608cd791', '2026-12-22 03:14:25.486767+00');
INSERT INTO public.ochna_schema_versions VALUES (3, '{"change": "create_collection", "collection": "note", "operations": [{"flex": true, "kind": "create_table", "class": "instant", "table": "c_note", "columns": [{"id": "a6c0b710-a368-4cf5-85e2-dc261ca9387b", "name": "title", "type": "string", "unique": false, "default": null, "nullable": true}, {"id": "e493d32f-87b1-4540-80e7-69c79a2de081", "name": "stars", "type": "integer", "unique": false, "default": null, "nullable": true}, {"id": "2f44f2f0-7c1f-4934-9227-859a0b1664ac", "name": "meta", "type": "json", "unique": false, "default": null, "nullable": true}]}]}', 'node-608cd791', '2026-12-22 03:14:25.509813+00');
INSERT INTO public.ochna_schema_versions VALUES (4, '{"change": "add_field", "collection": "article", "operations": [{"kind": "add_column", "class": "instant", "field": {"id": "1b2d636a-963b-44b4-8861-677fc1d4f56a", "name": "summary", "type": "text", "unique": false, "default": null, "nullable": true}, "table": "c_article"}]}', 'node-608cd791', '2026-12-22 03:14:26.20967+00');
INSERT INTO public.ochna_users VALUES ('9fe0a512-a810-4401-b0a1-e5ba5ccea21a', 'admin@example.com', '$argon2id$v=19$m=47104,t=1,p=1$NTL7T8nGEIkMkmGVNzABwA$gy5ykaU21hurUsJTJxCOZC7BCOpl2DTkkovwzQM/xWs', NULL, NULL, 'active', 'd6a13102-5916-4887-adf2-25fff2560411', '2026-12-22 03:14:21.971807+00', '2026-12-22 03:14:21.971807+00', '2026-12-22 03:14:25.44896+00');
INSERT INTO public.ochna_users VALUES ('45cd8e80-8bf8-468f-9e54-d84dea9915d6', 'editor@example.com', '$argon2id$v=19$m=47104,t=1,p=1$AlfGYCDuxqaAxd8w/Ut35A$tJ2PmOn7dYZU6u/dPJCAjBd5J1jKKiE+hk0MA39N1NI', NULL, NULL, 'active', '98ae47bc-3b89-4781-ab68-f00b8291d26c', '2026-12-22 03:14:26.132654+00', '2026-12-22 03:14:26.132654+00', NULL);
SELECT pg_catalog.setval('public.ochna_activity_id_seq', 21, true);
SELECT pg_catalog.setval('public.ochna_item_draft_version_seq', 1, true);
SELECT pg_catalog.setval('public.ochna_migrations_id_seq', 6, true);
SELECT pg_catalog.setval('public.ochna_omni_attempts_id_seq', 1, false);
SELECT pg_catalog.setval('public.ochna_revisions_id_seq', 16, true);
ALTER TABLE ONLY public._sqlx_migrations
    ADD CONSTRAINT _sqlx_migrations_pkey PRIMARY KEY (version);
ALTER TABLE ONLY public.c_article
    ADD CONSTRAINT c_article_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.c_post
    ADD CONSTRAINT c_post_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_activity
    ADD CONSTRAINT ochna_activity_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_agent_tokens
    ADD CONSTRAINT ochna_agent_tokens_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_agent_usage
    ADD CONSTRAINT ochna_agent_usage_pkey PRIMARY KEY (agent_id, day);
ALTER TABLE ONLY public.ochna_agents
    ADD CONSTRAINT ochna_agents_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_api_tokens
    ADD CONSTRAINT ochna_api_tokens_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_audit_migrations
    ADD CONSTRAINT ochna_audit_migrations_pkey PRIMARY KEY (name);
ALTER TABLE ONLY public.ochna_auth_migrations
    ADD CONSTRAINT ochna_auth_migrations_pkey PRIMARY KEY (name);
ALTER TABLE ONLY public.ochna_change_ops
    ADD CONSTRAINT ochna_change_ops_pkey PRIMARY KEY (change_set_id, seq);
ALTER TABLE ONLY public.ochna_change_sets
    ADD CONSTRAINT ochna_change_sets_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_changeset_migrations
    ADD CONSTRAINT ochna_changeset_migrations_pkey PRIMARY KEY (name);
ALTER TABLE ONLY public.ochna_collections
    ADD CONSTRAINT ochna_collections_name_key UNIQUE (name);
ALTER TABLE ONLY public.ochna_collections
    ADD CONSTRAINT ochna_collections_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_collections
    ADD CONSTRAINT ochna_collections_table_name_key UNIQUE (table_name);
ALTER TABLE ONLY public.ochna_fields
    ADD CONSTRAINT ochna_fields_collection_id_name_key UNIQUE (collection_id, name);
ALTER TABLE ONLY public.ochna_fields
    ADD CONSTRAINT ochna_fields_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_item_drafts
    ADD CONSTRAINT ochna_item_drafts_pkey PRIMARY KEY (collection, item_key);
ALTER TABLE ONLY public.ochna_migrations
    ADD CONSTRAINT ochna_migrations_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_migrations
    ADD CONSTRAINT ochna_migrations_version_seq_key UNIQUE (version, seq);
ALTER TABLE ONLY public.ochna_omni_attempts
    ADD CONSTRAINT ochna_omni_attempts_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_omni_channels
    ADD CONSTRAINT ochna_omni_channels_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_omni_deliveries
    ADD CONSTRAINT ochna_omni_deliveries_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_omni_deliveries
    ADD CONSTRAINT ochna_omni_deliveries_post_id_channel_id_key UNIQUE (post_id, channel_id);
ALTER TABLE ONLY public.ochna_omni_migrations
    ADD CONSTRAINT ochna_omni_migrations_pkey PRIMARY KEY (name);
ALTER TABLE ONLY public.ochna_omni_posts
    ADD CONSTRAINT ochna_omni_posts_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_permissions
    ADD CONSTRAINT ochna_permissions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_refresh_tokens
    ADD CONSTRAINT ochna_refresh_tokens_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_relations
    ADD CONSTRAINT ochna_relations_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_relations
    ADD CONSTRAINT ochna_relations_source_collection_id_name_key UNIQUE (source_collection_id, name);
ALTER TABLE ONLY public.ochna_revisions
    ADD CONSTRAINT ochna_revisions_collection_item_key_version_key UNIQUE (collection, item_key, version);
ALTER TABLE ONLY public.ochna_revisions
    ADD CONSTRAINT ochna_revisions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_roles
    ADD CONSTRAINT ochna_roles_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ochna_schema_counter
    ADD CONSTRAINT ochna_schema_counter_pkey PRIMARY KEY (singleton);
ALTER TABLE ONLY public.ochna_schema_versions
    ADD CONSTRAINT ochna_schema_versions_pkey PRIMARY KEY (version);
ALTER TABLE ONLY public.ochna_users
    ADD CONSTRAINT ochna_users_pkey PRIMARY KEY (id);
CREATE UNIQUE INDEX c_article_slug_key ON public.c_article USING btree (slug);
CREATE INDEX c_post_status_key ON public.c_post USING btree (status);
CREATE INDEX ochna_activity_action_idx ON public.ochna_activity USING btree (action, id DESC);
CREATE INDEX ochna_activity_actor_idx ON public.ochna_activity USING btree (actor_id, id DESC);
CREATE INDEX ochna_activity_at_idx ON public.ochna_activity USING btree (at DESC, id DESC);
CREATE INDEX ochna_activity_change_set_idx ON public.ochna_activity USING btree (change_set_id) WHERE (change_set_id IS NOT NULL);
CREATE INDEX ochna_activity_item_idx ON public.ochna_activity USING btree (collection, item_key, id DESC);
CREATE INDEX ochna_agent_tokens_agent_idx ON public.ochna_agent_tokens USING btree (agent_id);
CREATE UNIQUE INDEX ochna_agent_tokens_hash_key ON public.ochna_agent_tokens USING btree (token_hash);
CREATE INDEX ochna_agents_cap_role_idx ON public.ochna_agents USING btree (cap_role_id);
CREATE INDEX ochna_agents_owner_idx ON public.ochna_agents USING btree (owner_user_id);
CREATE UNIQUE INDEX ochna_api_tokens_hash_key ON public.ochna_api_tokens USING btree (token_hash);
CREATE INDEX ochna_api_tokens_user_idx ON public.ochna_api_tokens USING btree (user_id);
CREATE INDEX ochna_change_sets_author_idx ON public.ochna_change_sets USING btree (author_id, created_at DESC);
CREATE INDEX ochna_change_sets_status_idx ON public.ochna_change_sets USING btree (status, created_at DESC);
CREATE INDEX ochna_change_sets_undo_of_idx ON public.ochna_change_sets USING btree (undo_of) WHERE (undo_of IS NOT NULL);
CREATE INDEX ochna_omni_attempts_delivery_idx ON public.ochna_omni_attempts USING btree (delivery_id, id);
CREATE UNIQUE INDEX ochna_omni_channels_name_idx ON public.ochna_omni_channels USING btree (lower(name));
CREATE INDEX ochna_omni_deliveries_channel_idx ON public.ochna_omni_deliveries USING btree (channel_id, state);
CREATE INDEX ochna_omni_deliveries_due_idx ON public.ochna_omni_deliveries USING btree (next_attempt_at) WHERE (state = 'queued'::text);
CREATE INDEX ochna_omni_deliveries_lease_idx ON public.ochna_omni_deliveries USING btree (locked_until) WHERE (state = 'sending'::text);
CREATE INDEX ochna_omni_posts_source_idx ON public.ochna_omni_posts USING btree (source_collection, source_item) WHERE (source_collection IS NOT NULL);
CREATE INDEX ochna_omni_posts_status_idx ON public.ochna_omni_posts USING btree (status, created_at DESC);
CREATE INDEX ochna_permissions_collection_idx ON public.ochna_permissions USING btree (collection);
CREATE UNIQUE INDEX ochna_permissions_unique ON public.ochna_permissions USING btree (role_id, collection, action) NULLS NOT DISTINCT;
CREATE INDEX ochna_refresh_tokens_expires_idx ON public.ochna_refresh_tokens USING btree (expires_at);
CREATE INDEX ochna_refresh_tokens_family_idx ON public.ochna_refresh_tokens USING btree (family_id);
CREATE UNIQUE INDEX ochna_refresh_tokens_hash_key ON public.ochna_refresh_tokens USING btree (token_hash);
CREATE INDEX ochna_refresh_tokens_user_active_idx ON public.ochna_refresh_tokens USING btree (user_id) WHERE (revoked_at IS NULL);
CREATE INDEX ochna_revisions_activity_idx ON public.ochna_revisions USING btree (activity_id);
CREATE UNIQUE INDEX ochna_roles_name_key ON public.ochna_roles USING btree (lower(name));
CREATE UNIQUE INDEX ochna_users_email_key ON public.ochna_users USING btree (email);
CREATE INDEX ochna_users_role_id_idx ON public.ochna_users USING btree (role_id);
CREATE INDEX ochna_users_status_idx ON public.ochna_users USING btree (status);
CREATE TRIGGER ochna_activity_append_only BEFORE DELETE OR UPDATE ON public.ochna_activity FOR EACH ROW EXECUTE FUNCTION public.ochna_audit_append_only();
CREATE TRIGGER ochna_activity_no_truncate BEFORE TRUNCATE ON public.ochna_activity FOR EACH STATEMENT EXECUTE FUNCTION public.ochna_audit_append_only();
CREATE TRIGGER ochna_permissions_notify AFTER INSERT OR DELETE OR UPDATE OR TRUNCATE ON public.ochna_permissions FOR EACH STATEMENT EXECUTE FUNCTION public.ochna_auth_notify();
CREATE TRIGGER ochna_revisions_append_only BEFORE DELETE OR UPDATE ON public.ochna_revisions FOR EACH ROW EXECUTE FUNCTION public.ochna_audit_append_only();
CREATE TRIGGER ochna_revisions_no_truncate BEFORE TRUNCATE ON public.ochna_revisions FOR EACH STATEMENT EXECUTE FUNCTION public.ochna_audit_append_only();
ALTER TABLE ONLY public.ochna_agent_tokens
    ADD CONSTRAINT ochna_agent_tokens_agent_id_fkey FOREIGN KEY (agent_id) REFERENCES public.ochna_agents(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_agent_usage
    ADD CONSTRAINT ochna_agent_usage_agent_id_fkey FOREIGN KEY (agent_id) REFERENCES public.ochna_agents(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_agents
    ADD CONSTRAINT ochna_agents_cap_role_id_fkey FOREIGN KEY (cap_role_id) REFERENCES public.ochna_roles(id) ON DELETE RESTRICT;
ALTER TABLE ONLY public.ochna_agents
    ADD CONSTRAINT ochna_agents_owner_user_id_fkey FOREIGN KEY (owner_user_id) REFERENCES public.ochna_users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_api_tokens
    ADD CONSTRAINT ochna_api_tokens_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.ochna_users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_change_ops
    ADD CONSTRAINT ochna_change_ops_change_set_id_fkey FOREIGN KEY (change_set_id) REFERENCES public.ochna_change_sets(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_change_sets
    ADD CONSTRAINT ochna_change_sets_undo_of_fkey FOREIGN KEY (undo_of) REFERENCES public.ochna_change_sets(id);
ALTER TABLE ONLY public.ochna_fields
    ADD CONSTRAINT ochna_fields_collection_id_fkey FOREIGN KEY (collection_id) REFERENCES public.ochna_collections(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_migrations
    ADD CONSTRAINT ochna_migrations_version_fkey FOREIGN KEY (version) REFERENCES public.ochna_schema_versions(version);
ALTER TABLE ONLY public.ochna_omni_attempts
    ADD CONSTRAINT ochna_omni_attempts_delivery_id_fkey FOREIGN KEY (delivery_id) REFERENCES public.ochna_omni_deliveries(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_omni_deliveries
    ADD CONSTRAINT ochna_omni_deliveries_channel_id_fkey FOREIGN KEY (channel_id) REFERENCES public.ochna_omni_channels(id);
ALTER TABLE ONLY public.ochna_omni_deliveries
    ADD CONSTRAINT ochna_omni_deliveries_post_id_fkey FOREIGN KEY (post_id) REFERENCES public.ochna_omni_posts(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_permissions
    ADD CONSTRAINT ochna_permissions_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.ochna_roles(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_refresh_tokens
    ADD CONSTRAINT ochna_refresh_tokens_replaced_by_fkey FOREIGN KEY (replaced_by) REFERENCES public.ochna_refresh_tokens(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.ochna_refresh_tokens
    ADD CONSTRAINT ochna_refresh_tokens_user_id_fkey FOREIGN KEY (user_id) REFERENCES public.ochna_users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_relations
    ADD CONSTRAINT ochna_relations_source_collection_id_fkey FOREIGN KEY (source_collection_id) REFERENCES public.ochna_collections(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_relations
    ADD CONSTRAINT ochna_relations_target_collection_id_fkey FOREIGN KEY (target_collection_id) REFERENCES public.ochna_collections(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ochna_revisions
    ADD CONSTRAINT ochna_revisions_activity_id_fkey FOREIGN KEY (activity_id) REFERENCES public.ochna_activity(id);
ALTER TABLE ONLY public.ochna_users
    ADD CONSTRAINT ochna_users_role_id_fkey FOREIGN KEY (role_id) REFERENCES public.ochna_roles(id) ON DELETE RESTRICT;
