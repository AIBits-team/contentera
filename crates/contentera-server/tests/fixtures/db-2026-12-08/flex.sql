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
CREATE TABLE public.flex_attribute_versions (
    attribute_id integer NOT NULL,
    version integer NOT NULL,
    name text NOT NULL,
    value_type text NOT NULL,
    required boolean NOT NULL,
    default_value jsonb,
    change text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    is_unique boolean DEFAULT false NOT NULL
);
CREATE TABLE public.flex_attributes (
    id integer NOT NULL,
    collection text NOT NULL,
    name text NOT NULL,
    value_type text NOT NULL,
    required boolean DEFAULT false NOT NULL,
    default_value jsonb,
    version integer DEFAULT 1 NOT NULL,
    inferred boolean DEFAULT false NOT NULL,
    retired_at timestamp with time zone,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    is_unique boolean DEFAULT false NOT NULL,
    CONSTRAINT flex_attributes_value_type_check CHECK ((value_type = ANY (ARRAY['string'::text, 'text'::text, 'integer'::text, 'bigint'::text, 'boolean'::text, 'decimal'::text, 'timestamp'::text, 'uuid'::text, 'json'::text])))
);
ALTER TABLE public.flex_attributes ALTER COLUMN id ADD GENERATED ALWAYS AS IDENTITY (
    SEQUENCE NAME public.flex_attributes_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1
);
CREATE TABLE public.flex_collections (
    name text NOT NULL,
    schema_version bigint DEFAULT 1 NOT NULL,
    infer_attributes boolean DEFAULT true NOT NULL,
    projection boolean DEFAULT true NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    max_attributes integer DEFAULT 256 NOT NULL,
    CONSTRAINT flex_collections_max_attributes_check CHECK (((max_attributes >= 1) AND (max_attributes <= 1000)))
);
CREATE TABLE public.flex_entities (
    id uuid NOT NULL,
    collection text NOT NULL,
    created_at timestamp with time zone DEFAULT now() NOT NULL,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    version bigint DEFAULT 1 NOT NULL,
    doc jsonb
);
CREATE TABLE public.flex_v_bigint (
    entity_id uuid NOT NULL,
    attr_id integer NOT NULL,
    value bigint NOT NULL
);
CREATE TABLE public.flex_v_boolean (
    entity_id uuid NOT NULL,
    attr_id integer NOT NULL,
    value boolean NOT NULL
);
CREATE TABLE public.flex_v_decimal (
    entity_id uuid NOT NULL,
    attr_id integer NOT NULL,
    value numeric NOT NULL
);
CREATE TABLE public.flex_v_integer (
    entity_id uuid NOT NULL,
    attr_id integer NOT NULL,
    value integer NOT NULL
);
CREATE TABLE public.flex_v_json (
    entity_id uuid NOT NULL,
    attr_id integer NOT NULL,
    value jsonb NOT NULL
);
CREATE TABLE public.flex_v_string (
    entity_id uuid NOT NULL,
    attr_id integer NOT NULL,
    value character varying(255) NOT NULL
);
CREATE TABLE public.flex_v_text (
    entity_id uuid NOT NULL,
    attr_id integer NOT NULL,
    value text NOT NULL
);
CREATE TABLE public.flex_v_timestamp (
    entity_id uuid NOT NULL,
    attr_id integer NOT NULL,
    value timestamp with time zone NOT NULL
);
CREATE TABLE public.flex_v_uuid (
    entity_id uuid NOT NULL,
    attr_id integer NOT NULL,
    value uuid NOT NULL
);
INSERT INTO public._sqlx_migrations VALUES (1, 'flex', '2026-12-22 03:14:21.99402+00', true, '\xc8949935cac33fd85209337ee8dffa68c9f70f72cbf975fe6697e60347bbef62563e4f456fcf8cccaf8f69c907f58bbc', 14699201);
INSERT INTO public._sqlx_migrations VALUES (2, 'max attributes', '2026-12-22 03:14:22.009666+00', true, '\x0f8ebac7789a2319db7f04347ed83fdd80637b314d7d98688fac1dfe726e7391074861a4e4a4cbbd82ea99b13f2ac167', 1226647);
INSERT INTO public._sqlx_migrations VALUES (3, 'unique', '2026-12-22 03:14:22.011332+00', true, '\x5177c7095d5943ae3ba5539b58e1c017ae861562b4ea09b4fa810f2e149b4e2993cdc9d63e0a8e84cd553ea424cffbad', 1213425);
INSERT INTO public.flex_attribute_versions VALUES (1, 1, 'title', 'string', false, NULL, 'defined', '2026-12-22 03:14:25.521839+00', false);
INSERT INTO public.flex_attribute_versions VALUES (2, 1, 'stars', 'integer', false, NULL, 'defined', '2026-12-22 03:14:25.526746+00', false);
INSERT INTO public.flex_attribute_versions VALUES (3, 1, 'meta', 'json', false, NULL, 'defined', '2026-12-22 03:14:25.531091+00', false);
INSERT INTO public.flex_attributes OVERRIDING SYSTEM VALUE VALUES (1, 'note', 'title', 'string', false, NULL, 1, false, NULL, '2026-12-22 03:14:25.521839+00', '2026-12-22 03:14:25.521839+00', false);
INSERT INTO public.flex_attributes OVERRIDING SYSTEM VALUE VALUES (2, 'note', 'stars', 'integer', false, NULL, 1, false, NULL, '2026-12-22 03:14:25.526746+00', '2026-12-22 03:14:25.526746+00', false);
INSERT INTO public.flex_attributes OVERRIDING SYSTEM VALUE VALUES (3, 'note', 'meta', 'json', false, NULL, 1, false, NULL, '2026-12-22 03:14:25.531091+00', '2026-12-22 03:14:25.531091+00', false);
INSERT INTO public.flex_collections VALUES ('note', 4, false, true, '2026-12-22 03:14:25.513166+00', 256);
INSERT INTO public.flex_entities VALUES ('3951455a-2909-41a2-a3e6-8b3359846f96', 'note', '2026-12-22 03:14:25.603191+00', '2026-12-22 03:14:25.603191+00', 1, '{"meta": {"k": 1}, "stars": 5, "title": "flexible"}');
INSERT INTO public.flex_v_integer VALUES ('3951455a-2909-41a2-a3e6-8b3359846f96', 2, 5);
INSERT INTO public.flex_v_json VALUES ('3951455a-2909-41a2-a3e6-8b3359846f96', 3, '{"k": 1}');
INSERT INTO public.flex_v_string VALUES ('3951455a-2909-41a2-a3e6-8b3359846f96', 1, 'flexible');
SELECT pg_catalog.setval('public.flex_attributes_id_seq', 3, true);
ALTER TABLE ONLY public._sqlx_migrations
    ADD CONSTRAINT _sqlx_migrations_pkey PRIMARY KEY (version);
ALTER TABLE ONLY public.flex_attribute_versions
    ADD CONSTRAINT flex_attribute_versions_pkey PRIMARY KEY (attribute_id, version);
ALTER TABLE ONLY public.flex_attributes
    ADD CONSTRAINT flex_attributes_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.flex_collections
    ADD CONSTRAINT flex_collections_pkey PRIMARY KEY (name);
ALTER TABLE ONLY public.flex_entities
    ADD CONSTRAINT flex_entities_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.flex_v_bigint
    ADD CONSTRAINT flex_v_bigint_pkey PRIMARY KEY (entity_id, attr_id);
ALTER TABLE ONLY public.flex_v_boolean
    ADD CONSTRAINT flex_v_boolean_pkey PRIMARY KEY (entity_id, attr_id);
ALTER TABLE ONLY public.flex_v_decimal
    ADD CONSTRAINT flex_v_decimal_pkey PRIMARY KEY (entity_id, attr_id);
ALTER TABLE ONLY public.flex_v_integer
    ADD CONSTRAINT flex_v_integer_pkey PRIMARY KEY (entity_id, attr_id);
ALTER TABLE ONLY public.flex_v_json
    ADD CONSTRAINT flex_v_json_pkey PRIMARY KEY (entity_id, attr_id);
ALTER TABLE ONLY public.flex_v_string
    ADD CONSTRAINT flex_v_string_pkey PRIMARY KEY (entity_id, attr_id);
ALTER TABLE ONLY public.flex_v_text
    ADD CONSTRAINT flex_v_text_pkey PRIMARY KEY (entity_id, attr_id);
ALTER TABLE ONLY public.flex_v_timestamp
    ADD CONSTRAINT flex_v_timestamp_pkey PRIMARY KEY (entity_id, attr_id);
ALTER TABLE ONLY public.flex_v_uuid
    ADD CONSTRAINT flex_v_uuid_pkey PRIMARY KEY (entity_id, attr_id);
CREATE UNIQUE INDEX flex_attributes_live_name ON public.flex_attributes USING btree (collection, name) WHERE (retired_at IS NULL);
CREATE INDEX flex_entities_collection_created ON public.flex_entities USING btree (collection, created_at, id);
CREATE INDEX flex_entities_collection_id ON public.flex_entities USING btree (collection, id);
CREATE INDEX flex_v_bigint_av ON public.flex_v_bigint USING btree (attr_id, value, entity_id);
CREATE INDEX flex_v_boolean_av ON public.flex_v_boolean USING btree (attr_id, value, entity_id);
CREATE INDEX flex_v_decimal_av ON public.flex_v_decimal USING btree (attr_id, value, entity_id);
CREATE INDEX flex_v_integer_av ON public.flex_v_integer USING btree (attr_id, value, entity_id);
CREATE INDEX flex_v_json_a ON public.flex_v_json USING btree (attr_id, entity_id);
CREATE INDEX flex_v_json_gin ON public.flex_v_json USING gin (value jsonb_path_ops);
CREATE INDEX flex_v_string_av ON public.flex_v_string USING btree (attr_id, value, entity_id);
CREATE INDEX flex_v_text_av ON public.flex_v_text USING btree (attr_id, "left"(value, 200), entity_id);
CREATE INDEX flex_v_timestamp_av ON public.flex_v_timestamp USING btree (attr_id, value, entity_id);
CREATE INDEX flex_v_uuid_av ON public.flex_v_uuid USING btree (attr_id, value, entity_id);
ALTER TABLE ONLY public.flex_attribute_versions
    ADD CONSTRAINT flex_attribute_versions_attribute_id_fkey FOREIGN KEY (attribute_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_attributes
    ADD CONSTRAINT flex_attributes_collection_fkey FOREIGN KEY (collection) REFERENCES public.flex_collections(name) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_entities
    ADD CONSTRAINT flex_entities_collection_fkey FOREIGN KEY (collection) REFERENCES public.flex_collections(name) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_bigint
    ADD CONSTRAINT flex_v_bigint_attr_id_fkey FOREIGN KEY (attr_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_bigint
    ADD CONSTRAINT flex_v_bigint_entity_id_fkey FOREIGN KEY (entity_id) REFERENCES public.flex_entities(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_boolean
    ADD CONSTRAINT flex_v_boolean_attr_id_fkey FOREIGN KEY (attr_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_boolean
    ADD CONSTRAINT flex_v_boolean_entity_id_fkey FOREIGN KEY (entity_id) REFERENCES public.flex_entities(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_decimal
    ADD CONSTRAINT flex_v_decimal_attr_id_fkey FOREIGN KEY (attr_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_decimal
    ADD CONSTRAINT flex_v_decimal_entity_id_fkey FOREIGN KEY (entity_id) REFERENCES public.flex_entities(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_integer
    ADD CONSTRAINT flex_v_integer_attr_id_fkey FOREIGN KEY (attr_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_integer
    ADD CONSTRAINT flex_v_integer_entity_id_fkey FOREIGN KEY (entity_id) REFERENCES public.flex_entities(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_json
    ADD CONSTRAINT flex_v_json_attr_id_fkey FOREIGN KEY (attr_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_json
    ADD CONSTRAINT flex_v_json_entity_id_fkey FOREIGN KEY (entity_id) REFERENCES public.flex_entities(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_string
    ADD CONSTRAINT flex_v_string_attr_id_fkey FOREIGN KEY (attr_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_string
    ADD CONSTRAINT flex_v_string_entity_id_fkey FOREIGN KEY (entity_id) REFERENCES public.flex_entities(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_text
    ADD CONSTRAINT flex_v_text_attr_id_fkey FOREIGN KEY (attr_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_text
    ADD CONSTRAINT flex_v_text_entity_id_fkey FOREIGN KEY (entity_id) REFERENCES public.flex_entities(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_timestamp
    ADD CONSTRAINT flex_v_timestamp_attr_id_fkey FOREIGN KEY (attr_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_timestamp
    ADD CONSTRAINT flex_v_timestamp_entity_id_fkey FOREIGN KEY (entity_id) REFERENCES public.flex_entities(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_uuid
    ADD CONSTRAINT flex_v_uuid_attr_id_fkey FOREIGN KEY (attr_id) REFERENCES public.flex_attributes(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.flex_v_uuid
    ADD CONSTRAINT flex_v_uuid_entity_id_fkey FOREIGN KEY (entity_id) REFERENCES public.flex_entities(id) ON DELETE CASCADE;
