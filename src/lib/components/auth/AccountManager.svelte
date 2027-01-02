<script lang="ts">
import { type AccountRefresh, Icon, Image, PlayerHead, SignInModal, app, error } from "#lib";

let now = $state(Date.now());
let accountSwitcherOpen = $state(false);
let refreshResult = $state<AccountRefresh | null>(null);

const authService = app.authService;

let currentAccount = $derived(authService.activeAccount);
let accounts = $derived(authService.accounts);

let accountStatus = $derived(authService.getAccountStatus(currentAccount, now));
let accountDisplayName = $derived(authService.getAccountDisplayName(currentAccount));
let accountAvatarTitle = $derived(authService.getAccountAvatarTitle(currentAccount));
let accountUuid = $derived(authService.getAccountUuid(currentAccount));
let tokenExpiryDisplay = $derived(authService.formatTokenExpiry(currentAccount, now));

let isLoading = $derived(authService.loading || authService.authenticating || authService.refreshing);

// The result only says something about the account that was refreshed
let shownResult = $derived(refreshResult?.account.local_id === currentAccount?.local_id ? refreshResult : null);

const SERVER_STATES = { online: "Online", failing: "Having problems", unreachable: "Unreachable" };

$effect(() => {
  const interval = setInterval(() => {
    now = Date.now();
  }, 1000);

  return () => clearInterval(interval);
});

function getAccountStatusLabel(account: typeof currentAccount) {
  const status = authService.getAccountStatus(account, now);

  switch (status) {
    case "online":
      return "Online";
    case "expired":
      return "Expired";
    default:
      return "Offline";
  }
}

function getAccountStatusClass(account: typeof currentAccount) {
  return authService.getAccountStatus(account, now);
}

async function selectAccount(account: NonNullable<typeof currentAccount>) {
  if (account.local_id === currentAccount?.local_id) {
    accountSwitcherOpen = false;
    return;
  }

  try {
    await authService.setActive(account);
    accountSwitcherOpen = false;
  } catch (err) {
    error("Failed to switch account:", err);
  }
}

async function refreshCurrentAccount() {
  if (!currentAccount || isLoading) return;

  refreshResult = null;

  try {
    refreshResult = await authService.refreshAccount(currentAccount);
  } catch (err) {
    error("Failed to refresh account:", err);
  }
}

function signIn(username?: string) {
  accountSwitcherOpen = false;
  refreshResult = null;

  // Clicking back into Kable from the browser shouldn't cancel it.
  void app.show(SignInModal, { username }, { isPersistent: true });
}

async function removeCurrentAccount() {
  if (!currentAccount) return;

  if (!confirm(`Remove "${accountDisplayName}" from your accounts?`)) {
    return;
  }

  try {
    await authService.removeActiveAccount();
  } catch (err) {
    error("Failed to remove account:", err);
  }
}
</script>

<svelte:options runes={true} />

<div class="account-manager">
  {#if currentAccount}
    <div class="account-content">
      <div class="account-main">
        <div class="account-avatar">
          {#key currentAccount.local_id}
            <PlayerHead size={72} account={currentAccount} />
          {/key}

          <span
            class="status-dot"
            class:online={accountStatus === "online"}
            class:offline={accountStatus === "offline"}
            class:expired={accountStatus === "expired"}
            title={getAccountStatusLabel(currentAccount)}
          ></span>
        </div>

        <div class="account-identity">
          <div class="account-name-row">
            <h3>{accountDisplayName}</h3>

            <span class="status-badge" class:online={accountStatus === "online"} class:offline={accountStatus === "offline"} class:expired={accountStatus === "expired"}>
              {getAccountStatusLabel(currentAccount)}
            </span>
          </div>

          <p class="account-description">
            {#if accountStatus === "online"}
              {tokenExpiryDisplay}
            {:else if accountStatus === "expired"}
              Your session has expired. Refresh it, or sign in again.
            {:else}
              This account is currently offline.
            {/if}
          </p>

          <span class="account-uuid" title={accountUuid}>
            {accountUuid}
          </span>
        </div>

        <div class="account-actions">
          <div class="account-switcher">
            <button
              class="switcher-button"
              class:open={accountSwitcherOpen}
              onclick={() => (accountSwitcherOpen = !accountSwitcherOpen)}
              aria-expanded={accountSwitcherOpen}
              aria-haspopup="listbox"
            >
              <Icon name="user" size="sm" />
              <span>Switch account</span>
              <Icon name="chevron-down" size="sm" />
            </button>

            {#if accountSwitcherOpen}
              <div class="switcher-menu" role="listbox">
                <div class="switcher-heading">Your accounts</div>

                {#each accounts as account (account.local_id)}
                  <button
                    class="account-option"
                    class:active={account.local_id === currentAccount.local_id}
                    onclick={() => selectAccount(account)}
                    role="option"
                    aria-selected={account.local_id === currentAccount.local_id}
                  >
                    <div class="option-avatar">
                      <PlayerHead size={36} {account} />

                      <span
                        class="option-status"
                        class:online={getAccountStatusClass(account) === "online"}
                        class:offline={getAccountStatusClass(account) === "offline"}
                        class:expired={getAccountStatusClass(account) === "expired"}
                      ></span>
                    </div>

                    <div class="option-details">
                      <span class="option-name">
                        {authService.getAccountDisplayName(account)}
                      </span>

                      <span class="option-status-text">
                        {getAccountStatusLabel(account)}
                      </span>
                    </div>

                    {#if account.local_id === currentAccount.local_id}
                      <Icon name="check" size="sm" />
                    {/if}
                  </button>
                {/each}

                <div class="menu-divider"></div>

                <button class="add-account-button" onclick={() => signIn()}>
                  <span class="add-icon">
                    <Icon name="plus" size="sm" />
                  </span>

                  <span>
                    <strong>Add account</strong>
                    <small>Sign in with Microsoft</small>
                  </span>
                </button>
              </div>
            {/if}
          </div>

          {#if accountStatus === "expired"}
            <button class="switcher-button sign-in" onclick={() => signIn(accountDisplayName)} disabled={isLoading}>
              <Icon name="user" size="sm" />
              <span>Sign in again</span>
            </button>
          {/if}

          <button class="switcher-button" onclick={refreshCurrentAccount} disabled={isLoading} title="Refresh your session and check the Microsoft and Mojang servers">
            <span class="refresh-icon" class:spinning={authService.refreshing}>
              <Icon name="refresh" size="sm" />
            </span>
            <span>{authService.refreshing ? "Refreshing..." : "Refresh"}</span>
          </button>

          <button class="remove-button" onclick={removeCurrentAccount} disabled={isLoading} title="Remove account" aria-label="Remove account">
            <Icon name="trash" size="sm" />
          </button>
        </div>
      </div>

      <div class="account-meta">
        <div class="meta-item">
          <span class="meta-label">Account</span>
          <span class="meta-value">{accountDisplayName}</span>
        </div>

        <div class="meta-item">
          <span class="meta-label">Authentication</span>

          <span class="meta-value" class:success={accountStatus === "online"} class:warning={accountStatus === "offline"} class:error={accountStatus === "expired"}>
            {#if accountStatus === "online"}
              {tokenExpiryDisplay}
            {:else if accountStatus === "expired"}
              Token expired
            {:else}
              Offline
            {/if}
          </span>
        </div>
      </div>

      {#if shownResult}
        <div class="refresh-result" class:failed={shownResult.problem} role="status">
          <div class="result-header">
            <Icon name={shownResult.problem ? "warning" : "success"} size="sm" />

            <p>{shownResult.problem ? authService.getProblemMessage(shownResult.problem) : "Your account was refreshed."}</p>

            {#if shownResult.problem === "sign_in_again"}
              <button class="switcher-button" onclick={() => signIn(accountDisplayName)}>Sign in again</button>
            {/if}

            <button class="close-button" onclick={() => (refreshResult = null)} aria-label="Close refresh result">
              <Icon name="x" size="sm" />
            </button>
          </div>

          <ul class="server-list">
            {#each shownResult.servers as server (server.host)}
              <li class={server.state} title={server.host}>
                <span>{server.name}</span>
                <span class="server-state">{SERVER_STATES[server.state]}</span>
              </li>
            {/each}
          </ul>

          {#if shownResult.details}
            <details>
              <summary>Technical details</summary>
              <code>{shownResult.details}</code>
            </details>
          {/if}
        </div>
      {/if}
    </div>
  {:else}
    <div class="empty-state">
      <div class="empty-icon">
        <Icon name="user-plus" size="lg" />
      </div>

      <div class="empty-content">
        <h3>No Microsoft account connected</h3>
        <p>Sign in with your Microsoft account to launch Minecraft and manage your profiles.</p>
      </div>

      <button class="microsoft-button" onclick={() => signIn()} disabled={isLoading}>
        <Image key="microsoft-logo" alt="" width="20px" height="20px" />
        <span>Sign in with Microsoft</span>
      </button>
    </div>
  {/if}
</div>

<style lang="scss">
.account-manager {
  width: 100%;
}

.account-content {
  display: flex;
  flex-direction: column;
}

.account-main {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  gap: $space-lg;
}

.account-avatar {
  position: relative;

  display: flex;
  align-items: center;
  justify-content: center;

  width: 76px;
  height: 76px;

  flex-shrink: 0;

  overflow: hidden;

  background: $color-surface-2;
  border: 1px solid $color-border;
  border-radius: $radius-md;
}

.status-dot {
  position: absolute;
  right: 3px;
  bottom: 3px;

  width: 13px;
  height: 13px;

  border: 3px solid $color-surface-2;
  border-radius: 50%;

  &.online {
    background: $color-success;
  }

  &.offline {
    background: $color-warning;
  }

  &.expired {
    background: $color-error;
  }
}

.account-identity {
  min-width: 0;
}

.account-name-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: $space-sm;

  h3 {
    min-width: 0;

    margin: 0;

    color: $color-text;
    font-size: $font-xl;
    font-weight: 650;
    line-height: $font-line-tight;

    overflow: hidden;
    text-overflow: ellipsis;
  }
}

.status-badge {
  display: inline-flex;
  align-items: center;
  gap: $space-xs;

  padding: $space-xs $space-sm;

  border: 1px solid;
  border-radius: $radius-round;

  font-size: $font-2xs;
  font-weight: 600;
  line-height: $font-line-tight;

  &::before {
    content: "";

    width: 5px;
    height: 5px;

    border-radius: 50%;
    background: currentColor;
  }

  &.online {
    color: $color-success;
    background: color-mix(in srgb, $color-success 8%, transparent);
    border-color: color-mix(in srgb, $color-success 20%, transparent);
  }

  &.offline {
    color: $color-warning;
    background: color-mix(in srgb, $color-warning 8%, transparent);
    border-color: color-mix(in srgb, $color-warning 20%, transparent);
  }

  &.expired {
    color: $color-error;
    background: color-mix(in srgb, $color-error 8%, transparent);
    border-color: color-mix(in srgb, $color-error 20%, transparent);
  }
}

.account-description {
  margin: $space-xs 0 0;

  color: $color-text-muted;
  font-size: $font-xs;
  line-height: $font-line-normal;
}

.account-uuid {
  display: block;

  max-width: min(100%, $layout-container-2);

  margin-top: $space-sm;

  color: $color-text-muted;

  font-family: $font-mono;
  font-size: $font-2xs;

  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  opacity: 0.7;
}

.account-actions {
  display: flex;
  align-items: center;
  gap: $space-sm;
}

.account-switcher {
  position: relative;
}

.switcher-button {
  display: flex;
  align-items: center;
  gap: $space-sm;

  height: 2.35rem;
  padding: 0 $space-md;

  color: $color-text-muted;
  background: $color-surface-2;

  border: 1px solid $color-border;
  border-radius: $radius-md;

  font-size: $font-xs;
  font-weight: 500;

  cursor: pointer;

  transition:
    color $motion-sm $motion-ease-in-out,
    border-color $motion-sm $motion-ease-in-out,
    background $motion-sm $motion-ease-in-out;

  &:disabled {
    cursor: not-allowed;
    opacity: 0.6;
  }

  &:hover:not(:disabled),
  &.open {
    color: $color-text;
    border-color: color-mix(in srgb, $color-accent 35%, $color-border);
    background: color-mix(in srgb, $color-accent 5%, $color-surface-2);
  }

  > :last-child {
    transition: transform $motion-sm $motion-ease-in-out;
  }

  &.open > :last-child {
    transform: rotate(180deg);
    color: $color-accent;
  }
}

.remove-button,
.close-button {
  display: flex;
  align-items: center;
  justify-content: center;

  width: 2.35rem;
  height: 2.35rem;
  padding: 0;

  color: $color-text-muted;
  background: transparent;

  border: 1px solid $color-border;
  border-radius: $radius-md;

  cursor: pointer;

  transition:
    color $motion-sm $motion-ease-in-out,
    border-color $motion-sm $motion-ease-in-out,
    background $motion-sm $motion-ease-in-out;

  &:hover:not(:disabled) {
    color: $color-error;
    border-color: color-mix(in srgb, $color-error 35%, $color-border);
    background: color-mix(in srgb, $color-error 6%, transparent);
  }

  &:disabled {
    cursor: not-allowed;
    opacity: 0.45;
  }
}

.switcher-menu {
  position: absolute;

  top: calc(100% + $space-sm);
  right: 0;

  z-index: $layout-z-dropdown;

  width: $layout-container-1;

  padding: $space-sm;

  background: $color-surface-3;

  border: 1px solid $color-border;
  border-radius: $radius-md;

  box-shadow: $shadows-4;
}

.switcher-heading {
  padding: $space-sm $space-sm;

  color: $color-text-muted;

  font-size: $font-2xs;
  font-weight: 700;
  letter-spacing: $font-tracking-wide;
  text-transform: uppercase;
}

.account-option {
  display: flex;
  align-items: center;
  gap: $space-md;

  width: 100%;
  min-height: 52px;

  padding: $space-sm $space-sm;

  color: $color-text;
  background: transparent;

  border: 1px solid transparent;
  border-radius: calc($radius-md - $radius-sm);

  cursor: pointer;
  text-align: left;

  transition:
    background $motion-sm $motion-ease-in-out,
    border-color $motion-sm $motion-ease-in-out;

  &:hover {
    background: $color-surface-2;
  }

  &.active {
    background: color-mix(in srgb, $color-accent 7%, transparent);
    border-color: color-mix(in srgb, $color-accent 15%, transparent);

    > :last-child {
      color: $color-accent;
    }
  }
}

.option-avatar {
  position: relative;

  width: 36px;
  height: 36px;

  flex-shrink: 0;

  border-radius: 50%;
}

.option-status {
  position: absolute;

  right: -1px;
  bottom: -1px;

  width: 9px;
  height: 9px;

  border: 2px solid $color-surface-3;
  border-radius: 50%;

  &.online {
    background: $color-success;
  }

  &.offline {
    background: $color-warning;
  }

  &.expired {
    background: $color-error;
  }
}

.option-details {
  min-width: 0;
  flex: 1;

  display: flex;
  flex-direction: column;
  gap: $space-2xs;
}

.option-name {
  color: $color-text;

  font-size: $font-xs;
  font-weight: 500;

  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.option-status-text {
  color: $color-text-muted;
  font-size: $font-2xs;
}

.menu-divider {
  height: 1px;
  margin: $space-xs 0;

  background: $color-border;
}

.add-account-button {
  display: flex;
  align-items: center;
  gap: $space-md;

  width: 100%;

  padding: $space-sm;

  color: $color-accent;
  background: transparent;

  border: 0;
  border-radius: calc($radius-md - $radius-sm);

  cursor: pointer;
  text-align: left;

  &:hover {
    background: color-mix(in srgb, $color-accent 7%, transparent);
  }

  strong,
  small {
    display: block;
  }

  strong {
    font-size: $font-xs;
    font-weight: 600;
  }

  small {
    margin-top: $space-2xs;

    color: $color-text-muted;
    font-size: $font-2xs;
  }
}

.add-icon {
  display: flex;
  align-items: center;
  justify-content: center;

  width: 36px;
  height: 36px;

  flex-shrink: 0;

  border: 1px dashed color-mix(in srgb, $color-accent 40%, $color-border);
  border-radius: 50%;
}

/* Secondary information */

.account-meta {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));

  margin-top: $space-lg;
  padding-top: $space-lg;

  border-top: 1px solid $color-border;
}

.meta-item {
  display: flex;
  flex-direction: column;
  gap: $space-xs;

  min-width: 0;

  &:not(:first-child) {
    padding-left: $space-lg;
    border-left: 1px solid $color-border;
  }
}

.meta-label {
  color: $color-text-muted;

  font-size: $font-2xs;
  font-weight: 600;

  letter-spacing: $font-tracking-wide;
  text-transform: uppercase;
}

.meta-value {
  min-width: 0;

  color: $color-text;

  font-size: $font-xs;
  font-weight: 500;

  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;

  &.success {
    color: $color-success;
  }

  &.warning {
    color: $color-warning;
  }

  &.error {
    color: $color-error;
  }
}

/* Refresh */

.refresh-icon {
  display: flex;

  &.spinning {
    animation: refresh-spin 1s linear infinite;
  }
}

@keyframes refresh-spin {
  to {
    transform: rotate(360deg);
  }
}

.refresh-result {
  --result-color: #{$color-success};

  display: flex;
  flex-direction: column;
  gap: $space-md;

  margin-top: $space-lg;
  padding: $space-md $space-lg;

  background: color-mix(in srgb, var(--result-color) 6%, $color-surface-2);

  border: 1px solid color-mix(in srgb, var(--result-color) 30%, $color-border);
  border-radius: $radius-md;

  font-size: $font-xs;

  &.failed {
    --result-color: #{$color-warning};
  }

  details {
    color: $color-text-muted;
  }

  summary {
    cursor: pointer;
  }

  code {
    display: block;

    margin-top: $space-sm;

    font-size: $font-2xs;
    overflow-wrap: anywhere;
    user-select: text;
  }
}

.result-header {
  display: flex;
  align-items: center;
  gap: $space-sm;

  color: var(--result-color);

  p {
    flex: 1;
    min-width: 0;

    margin: 0;

    color: $color-text;
    font-size: $font-xs;
    line-height: $font-line-normal;
  }
}

.server-list {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(15rem, 1fr));
  gap: $space-xs $space-lg;

  margin: 0;
  padding: 0;

  list-style: none;

  li {
    display: flex;
    align-items: center;
    gap: $space-sm;

    color: $color-text;

    &::before {
      content: "";

      width: 7px;
      height: 7px;

      flex-shrink: 0;

      background: $color-success;
      border-radius: 50%;
    }

    &.failing::before {
      background: $color-warning;
    }

    &.unreachable::before {
      background: $color-error;
    }
  }
}

.server-state {
  color: $color-text-muted;
  white-space: nowrap;
}

/* Empty state */

.empty-state {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  gap: $space-lg;

  padding: $space-xl;

  background: $color-surface-2;

  border: 1px solid $color-border;
  border-radius: $radius-md;
}

.empty-icon {
  display: flex;
  align-items: center;
  justify-content: center;

  width: 52px;
  height: 52px;

  color: $color-accent;

  background: color-mix(in srgb, $color-accent 8%, transparent);

  border: 1px solid color-mix(in srgb, $color-accent 18%, transparent);
  border-radius: $radius-md;
}

.empty-content {
  min-width: 0;

  h3 {
    margin: 0 0 $space-xs;

    color: $color-text;
    font-size: $font-md;
    font-weight: 600;
  }

  p {
    max-width: $layout-container-3;

    margin: 0;

    color: $color-text-muted;

    font-size: $font-xs;
    line-height: $font-line-normal;
  }
}

// The colours that Microsoft prescribes for its sign-in button.
.microsoft-button {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: $space-md;
  padding: $space-md $space-lg;

  color: #242424;
  background: #fff;
  border: 1px solid #8c8c8c;
  border-radius: $radius-sm;

  font-family:
    "Segoe UI",
    -apple-system,
    BlinkMacSystemFont,
    sans-serif;
  font-size: $font-sm;
  font-weight: 600;
  cursor: pointer;

  &:hover:not(:disabled) {
    background: #f3f3f3;
    border-color: #5e5e5e;
  }

  &:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }
}

/* Responsive */

@media (max-width: 800px) {
  .account-main {
    grid-template-columns: auto minmax(0, 1fr);
  }

  .account-actions {
    grid-column: 2;
  }
}

@media (max-width: 560px) {
  .account-main {
    grid-template-columns: auto minmax(0, 1fr);
    gap: $space-lg;
  }

  .account-avatar {
    width: 60px;
    height: 60px;
  }

  .account-name-row {
    h3 {
      font-size: $font-md;
    }
  }

  .account-actions {
    grid-column: 1 / -1;

    width: 100%;
  }

  .account-switcher {
    flex: 1;
  }

  .switcher-button {
    width: 100%;
    justify-content: center;
  }

  .remove-button {
    flex-shrink: 0;
  }

  .account-meta {
    grid-template-columns: 1fr;
    gap: $space-md;
  }

  .meta-item:not(:first-child) {
    padding-left: 0;
    padding-top: $space-md;

    border-top: 1px solid $color-border;
    border-left: 0;
  }

  .empty-state {
    grid-template-columns: 1fr;
    text-align: center;
  }

  .empty-icon {
    margin: 0 auto;
  }
}
</style>
