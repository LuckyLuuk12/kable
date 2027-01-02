<!-- @component
SignInModal - signs in with a Microsoft account, to add it or to renew its session.

Starts by itself: it copies the code and opens the page where the user has to paste it. The window
closes once the user has signed in, and closing it earlier cancels signing in.

@example
```ts
void app.show(SignInModal, { username: "Steve" }, { isPersistent: true });
```
-->
<script lang="ts">
import { app, error, Icon, Image } from "#lib";
import { clickSound } from "#lib/actions/index.js";
import { MODAL_CONTEXT, type ModalContext } from "#lib/utils/modal.js";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { getContext, onDestroy, onMount } from "svelte";

interface Props {
  /** The player whose session is renewed, absent when adding an account. */
  username?: string;
}

/** How long the button confirms that the code was copied. */
const COPIED_DURATION_MS = 2000;

const modal = getContext<ModalContext>(MODAL_CONTEXT);

let { username }: Props = $props();

let status = $state<"starting" | "waiting" | "failed">("starting");
let deviceCode: string | null = null;
let userCode = $state("");
let verificationUri = $state("");
let errorMessage = $state("");

let isBrowserOpened = $state(false);
let isCopied = $state(false);
let wasCopied = $state(false);
let isClosed = false;
let copiedTimeout: ReturnType<typeof setTimeout> | undefined;

const pageName = $derived(verificationUri.replace(/^https?:\/\/(www\.)?/, ""));

onMount(() => void signIn());

onDestroy(() => {
  isClosed = true;
  clearTimeout(copiedTimeout);
  cancel();
});

function cancel(): void {
  if (deviceCode === null) return;

  app.authService.cancelAuth(deviceCode).catch((err) => error("Failed to cancel signing in:", err));
  deviceCode = null;
}

async function signIn(): Promise<void> {
  status = "starting";

  try {
    const details = await app.authService.startAuth();

    deviceCode = details.device_code;

    if (isClosed) {
      cancel();
      return;
    }

    userCode = details.user_code;
    verificationUri = details.verification_uri;
    status = "waiting";

    // Copied first, so that the code can be pasted as soon as the page opens. Both can also be done by hand,
    // so a failure only changes what the window says.
    void copyCode().then(openBrowser);

    const account = await app.authService.completeAuth(details.device_code);

    deviceCode = null;
    app.notificationService.success(`Signed in as ${app.authService.getAccountDisplayName(account)}`);

    if (!isClosed) modal.dismiss();
  } catch (err) {
    deviceCode = null;

    if (isClosed) return;

    error("Failed to sign in:", err);
    errorMessage = err instanceof Error ? err.message : String(err);
    status = "failed";
  }
}

async function openBrowser(): Promise<void> {
  try {
    await app.authService.openSignInPage(verificationUri);
    isBrowserOpened = true;
  } catch (err) {
    error("Failed to open the sign-in page:", err);
    isBrowserOpened = false;
  }
}

async function copyCode(): Promise<void> {
  clearTimeout(copiedTimeout);

  try {
    await writeText(userCode);
    isCopied = true;
    wasCopied = true;
    copiedTimeout = setTimeout(() => (isCopied = false), COPIED_DURATION_MS);
  } catch (err) {
    error("Failed to copy the sign-in code:", err);
    isCopied = false;
    wasCopied = false;
  }
}
</script>

<div class="sign-in-dialog" role="dialog" aria-modal="true" aria-labelledby="sign-in-title">
  <Image key="microsoft-logo" alt="" width="36px" height="36px" />

  <h2 id="sign-in-title">{username ? `Sign in again as ${username}` : "Sign in with Microsoft"}</h2>

  {#if status === "failed"}
    <p class="error-message" role="alert">{errorMessage}</p>
  {:else if status === "starting"}
    <p>Opening your browser...</p>
  {:else}
    <p>
      {#if isBrowserOpened}
        {wasCopied ? "Paste this code in your browser. It's already copied." : "Enter this code in your browser."}
      {:else}
        Open <strong>{pageName}</strong> in a browser and enter this code:
      {/if}
    </p>

    <button use:clickSound class="code" type="button" onclick={copyCode} aria-label="Copy the code {userCode}">
      <code>{userCode}</code>
      <span class="copy" class:copied={isCopied}>
        <Icon name={isCopied ? "check" : "copy"} size="sm" />
        {isCopied ? "Copied" : "Copy"}
      </span>
    </button>

    {#if isBrowserOpened}
      <p class="hint">You can also sign in on another device at {pageName}. This window closes by itself when you're done.</p>
    {/if}

    <p class="waiting" role="status">
      <Icon name="loader-circle" size="sm" className="spin" />
      Waiting for you to sign in
    </p>
  {/if}

  <footer>
    <button use:clickSound class="button" type="button" onclick={() => modal.dismiss()}>Cancel</button>

    {#if status === "failed"}
      <button use:clickSound class="button primary" type="button" onclick={signIn}>Try again</button>
    {:else}
      <button use:clickSound class="button" class:primary={!isBrowserOpened} type="button" disabled={status === "starting"} onclick={openBrowser}>
        <Icon name="external-link" size="sm" />
        {isBrowserOpened ? "Open browser again" : "Open browser"}
      </button>
    {/if}
  </footer>
</div>

<style lang="scss">
.sign-in-dialog {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: $space-4;
  width: min(27rem, calc(100vw - $space-6));
  padding: $space-6 $space-5 $space-5;
  color: $color-text;
  background: $color-surface-1;
  border: 1px solid $color-border;
  border-radius: $space-3;
  box-shadow: 0 $space-5 $space-8 $color-overlay;
  text-align: center;
}

h2,
p {
  margin: 0;
}

h2 {
  font-size: $font-2xl;
  font-weight: 650;
}

p {
  color: $color-text-muted;
  font-size: $font-sm;
  line-height: $font-line-normal;
}

strong {
  color: $color-text;
}

.hint {
  font-size: $font-xs;
}

.code {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: $space-4;
  width: 100%;
  padding: $space-3 $space-4;
  color: $color-text;
  background: $color-surface-2;
  border: 1px solid $color-border;
  border-radius: $radius-md;
  font: inherit;
  cursor: pointer;

  &:hover {
    border-color: $color-accent;
  }

  code {
    color: inherit;
    background: none;
    font-size: $font-2xl;
    font-weight: 600;
    letter-spacing: $font-tracking-wider;
  }
}

.copy {
  display: inline-flex;
  align-items: center;
  gap: $space-1;
  color: $color-text-muted;
  font-size: $font-xs;

  &.copied {
    color: $color-success;
  }
}

.waiting {
  display: flex;
  align-items: center;
  gap: $space-2;
}

.error-message {
  width: 100%;
  padding: $space-3 $space-4;
  color: $color-text;
  background: $color-error-muted;
  border: 1px solid $color-error;
  border-radius: $space-2;
  overflow-wrap: anywhere;
}

footer {
  display: flex;
  justify-content: center;
  gap: $space-2;
  margin-top: $space-2;
}

.button {
  display: inline-flex;
  align-items: center;
  gap: $space-2;
  min-height: calc($space-6 + $space-1);
  padding: 0 $space-3;
  color: $color-text;
  background: transparent;
  border: 1px solid $color-border;
  border-radius: calc($space-2 - $radius-sm);
  font: inherit;
  font-size: $font-xs;
  font-weight: 600;
  cursor: pointer;

  &:hover:not(:disabled) {
    background: $color-hover;
  }

  &:disabled {
    cursor: not-allowed;
    opacity: 0.55;
  }

  &.primary {
    background: $color-accent;
    border-color: $color-accent;

    &:hover:not(:disabled) {
      background: $color-accent-hover;
    }
  }
}

.code,
.button {
  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }
}
</style>
