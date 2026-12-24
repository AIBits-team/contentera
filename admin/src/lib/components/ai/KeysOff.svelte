<!-- How to give the server a place for keys, for the person who runs it. -->
<script lang="ts">
  import { Alert } from '#lib/components/kit/index.ts';
</script>

<Alert tone="info" flush title="This server cannot store keys yet" testid="ai-keys-off">
  <p>
    The person who runs it sets <code class="wrap-anywhere">CONTENTERA_AI_SECRET_KEY</code> to the output of
    <code class="wrap-anywhere">openssl rand -base64 32</code> and restarts it, or turns on the Secret Manager. Keep a copy of that value: without it, every
    key has to be pasted again.
  </p>
  <p>An AI that needs no key, such as Ollama, can be connected now.</p>
</Alert>
