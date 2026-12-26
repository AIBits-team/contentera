# Content Studio MCP

Drive [Website Studio](http://localhost:8081/website) from Codex, Gemini CLI or Claude Code through a local stdio server. Playwright opens a fresh headless Chrome profile per run. No Docker rebuild or remote MCP endpoint is needed.

## Setup

From the Contentera repository root, use Node 22.9+ and installed Chrome or Chromium.

```sh
npm ci --ignore-scripts --prefix tools/content-studio-mcp
mkdir -p "$HOME/.config/contentera"
file="$HOME/.config/contentera/studio-test.env"
touch "$file"
chmod 600 "$file"
```

Edit that file privately. Use a dedicated local test account with Website Studio and AI access. Set CHROME_PATH only for a nonstandard executable. Process environment values take precedence.

```dotenv
STUDIO_EMAIL=your-test-account@example.com
STUDIO_PASSWORD="replace privately"
```

Run the matching registration command from the repository root in a trusted workspace. The checkout must stay at that path. Gemini may disable servers in untrusted folders. Only grant trust to workspaces you have reviewed.

```sh
server="$PWD/tools/content-studio-mcp/server.mjs"
codex mcp add content-studio -- node "$server"
claude mcp add --scope local --transport stdio content-studio -- node "$server"
gemini mcp add --scope project --transport stdio content-studio node "$server"
```

Start a new client session and try this prompt.

> Use Content Studio MCP in retry-fixture mode. Create a walking tour site. Review and approve the three-page plan, resume after the injected failure, and open Studio. Edit the first page headline to “Walk Kyoto”. Follow its main button in visitor mode. Check the destination at desktop, tablet and phone widths. Report failures and finish the run.

## Tool sequence

1. Use `studio_preflight` to check login and model availability. This does not run inference.
2. Call `studio_start` with a brief, unique operationId and mode. The default live mode uses the model configured in local Studio. Verify that configuration before sending prompts. fixture returns fixed model streams. retry-fixture also sends two malformed page results. All modes need the real local UI and login.
3. Poll `studio_status` with runId, afterEvent set to the previous lastEvent and waitMs up to 15000. At awaiting_approval use `studio_plan` to edit the plan and explicitly set approve to true to generate.
4. Use `studio_control` to pause, resume, preview, regenerate, openStudio, editPage, return to the board, visit or cancel. Call `studio_inspect` for one-based element numbers and optional JPEG. Use `studio_edit` for heading, description, drag, resize or undo. Use `studio_follow` for visitor navigation.
5. Use `studio_check` on a rendered page for overflow, 12-track totals, browser errors, blocked writes and optional text and page count. An unavailable grid check fails the overall check. Call `studio_finish` even after failure to discard the browser and retrieve the report.

Pass runId after start. Plan, control, edit and follow require expectedRevision from the latest result and a new operationId per action. Retry an identical request with the same ID. Refresh status after errors. One active run per server expires after 15 idle minutes. Event responses contain up to 30 recent events.

## Verification and limits

```sh
cd tools/content-studio-mcp
npm test
node test/smoke.mjs retry-fixture
node test/smoke.mjs live
```

The smoke tests expect three pages. Live model output can vary. Browser traffic is restricted to selected local routes including login and model calls. No save, publish, arbitrary navigation or script execution tools are exposed. Use a disposable instance with synthetic data. Login and live inference can create logs and consume resources. Screenshots and visible text are returned to the calling client and may reach its AI provider. Treat generated content as untrusted.

## Check a deployment

Call `studio_deployment_status` with a public path such as `/guides`, a viewport and optional `screenshot: true`. Compare its release ID, headings and screenshot with `studio_inspect` in the generated preview. This separate browser reads server HTML from localhost port 8082 with scripts disabled and no admin credentials. Publish, DNS changes and rollback require an administrator in Studio.

## Pair an open Website Studio tab

In the editor, open Ask AI and choose Pair MCP. Only pair with a trusted client using the same signed-in account. Give the temporary code to the client privately. This shares editable widget IDs and short labels for that page. The code expires after 15 minutes, on disconnect, or after a minute without editor heartbeats. Keep requests on the same server instance.

Call studio_live_inspect with room, then studio_live_propose with room, revision, widget ID, client and operation. Send working before a long task and cancel if abandoned. Inspect again for the latest revision before each proposal. Use edit or insert with heading, text, color or width, or up, down or remove. The editor reviews every suggestion. Queued means delivered to the relay, not accepted. These tools cannot save or publish. Existing isolated fixture runs stay separate.
