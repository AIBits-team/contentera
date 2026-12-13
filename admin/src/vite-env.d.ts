/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_CONTENTERA_URL?: string;
  readonly VITE_CONTENTERA_MOCK?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
