/** Demo accounts seeded by the mock backend; shown on the login page in mock mode. */
export const MOCK_CREDENTIALS = {
  admin: { email: 'admin@example.com', password: 'contentera-admin' },
  editor: { email: 'editor@example.com', password: 'contentera-editor' },
  reviewer: { email: 'reviewer@example.com', password: 'contentera-reviewer' }
} as const;

/** The demo agent of the editor and its fixed token (mock mode only; a real token is shown once when minted). */
export const MOCK_AGENT = {
  name: 'Content assistant',
  token: 'contentera_agt_mockdemoagent0000000000000000000000000000'
} as const;
