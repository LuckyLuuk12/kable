import { type AccountProblem, type AccountRefresh, type DeviceCodeResponse, type KableAccount, api, error as logError } from "#lib";
import { type UnlistenFn, listen } from "@tauri-apps/api/event";
import { SvelteDate } from "svelte/reactivity";
import type { Service } from "./app.svelte";

/** What the user can do about an account that could not be refreshed. */
const PROBLEM_MESSAGES: Record<AccountProblem, string> = {
  offline: "None of the sign-in servers can be reached. Check your internet connection and firewall.",
  servers_down: "The servers of Microsoft or Mojang are having problems. This is not caused by Kable, so try again later.",
  rate_limited: "Microsoft or Mojang received too many requests. Wait a few minutes before you try again.",
  sign_in_again: "Your Microsoft session has ended. Sign in again to keep using this account.",
  no_xbox_profile: "This Microsoft account has no Xbox profile. Create one at xbox.com, then try again.",
  child_account: "This is a child account. An adult has to add it to a Microsoft family before it can play.",
  no_minecraft_profile: "This account has no Minecraft profile. Check that it owns Minecraft: Java Edition and has a player name.",
  unknown: "Something unexpected went wrong while refreshing this account.",
};

export class AuthService implements Service {
  accounts = $state<KableAccount[]>([]);
  activeAccount = $state<KableAccount | null>(null);

  loading = $state(false);
  authenticating = $state(false);

  loaded = $state(false);

  refreshing = $state(false);

  private unlisten: UnlistenFn | null = null;

  async init() {
    if (this.loaded) return;

    this.loading = true;

    try {
      // The backend also refreshes accounts by itself, in the background and when a game is launched.
      this.unlisten ??= await listen("accounts-updated", () => {
        this.reload().catch((cause) => logError("Failed to reload accounts:", cause));
      });

      await this.reload();
      this.loaded = true;
    } finally {
      this.loading = false;
    }
  }

  private async reload() {
    const [accounts, active] = await Promise.all([api.listAccounts(), api.getActiveAccount()]);

    this.accounts = accounts;
    this.activeAccount = active;
  }

  /**
   * Refreshes an account now, even if its token is still valid, and checks the sign-in servers.
   * The backend announces the refreshed account itself.
   */
  async refreshAccount(account: KableAccount): Promise<AccountRefresh> {
    this.refreshing = true;

    try {
      return await api.refreshAccount(account.local_id);
    } finally {
      this.refreshing = false;
    }
  }

  getProblemMessage(problem: AccountProblem): string {
    return PROBLEM_MESSAGES[problem];
  }

  async startAuth(): Promise<DeviceCodeResponse> {
    this.authenticating = true;

    try {
      return await api.startAuthentication();
    } finally {
      this.authenticating = false;
    }
  }

  /**
   * Opens Microsoft's sign-in page in the browser, where the user has to enter the code.
   *
   * The address has to stay as it is: with the code filled in (`?otc=`), Microsoft refuses the sign-in.
   */
  async openSignInPage(verificationUri: string): Promise<void> {
    await api.openUrl(verificationUri);
  }

  /**
   * Stops waiting for the user to sign in, which makes `completeAuth` fail.
   */
  async cancelAuth(deviceCode: string): Promise<void> {
    await api.cancelAuthentication(deviceCode);
  }

  /**
   * Waits until the user has confirmed the code in their browser and adds their account.
   */
  async completeAuth(deviceCode: string): Promise<KableAccount> {
    this.authenticating = true;

    try {
      const account = await api.completeAuthentication(deviceCode);

      const existingIndex = this.accounts.findIndex((existing) => existing.local_id === account.local_id);

      if (existingIndex >= 0) {
        this.accounts = this.accounts.map((existing, index) => (index === existingIndex ? account : existing));
      } else {
        this.accounts = [...this.accounts, account];
      }

      // Signing in again replaces the session of the active account
      if (!this.activeAccount || this.activeAccount.local_id === account.local_id) {
        this.activeAccount = account;
      }

      return account;
    } finally {
      this.authenticating = false;
    }
  }

  async removeAccount(account: KableAccount) {
    const wasActive = this.activeAccount?.local_id === account.local_id;

    const updated = await api.removeAccount(account);
    this.accounts = updated;

    if (wasActive) {
      const nextAccount = updated[0] ?? null;

      if (nextAccount) {
        await this.setActive(nextAccount);
      } else {
        this.activeAccount = null;
      }
    }
  }

  async removeActiveAccount() {
    if (!this.activeAccount) return;

    await this.removeAccount(this.activeAccount);
  }

  async setActive(account: KableAccount) {
    try {
      await api.setActiveAccount(account);
      this.activeAccount = account;
    } catch (error) {
      console.error("Failed to set active account:", error);
      throw error;
    }
  }

  getAccountDisplayName(account: KableAccount | null): string {
    return account?.minecraft_profile?.name ?? account?.username ?? "Unknown User";
  }

  getAccountUuid(account: KableAccount | null): string {
    return account?.minecraft_profile?.id ?? "Unknown UUID";
  }

  getAccountAvatarTitle(account: KableAccount | null): string {
    return `${this.getAccountDisplayName(account)}'s avatar`;
  }

  getAccountStatus(account: KableAccount | null, now: number = Date.now()): "online" | "offline" | "expired" {
    if (!account) return "offline";

    // The backend clears the date of a session that it can't use anymore.
    const expiresAt = Date.parse(account.access_token_expires_at);

    return expiresAt > now ? "online" : "expired";
  }

  formatTokenExpiry(account: KableAccount | null, now: number = Date.now()): string {
    if (!account?.access_token_expires_at) {
      return "Expired";
    }

    const expiryDate = new SvelteDate(account.access_token_expires_at);
    const diff = expiryDate.getTime() - now;

    if (diff <= 0) return "Expired";

    const days = Math.floor(diff / (1000 * 60 * 60 * 24));
    const hours = Math.floor((diff % (1000 * 60 * 60 * 24)) / (1000 * 60 * 60));
    const minutes = Math.floor((diff % (1000 * 60 * 60)) / (1000 * 60));

    if (days > 0) {
      return `Expires in ${days} day${days > 1 ? "s" : ""}`;
    }

    if (hours > 0) {
      return `Expires in ${hours} hour${hours > 1 ? "s" : ""}`;
    }

    if (minutes > 0) {
      return `Expires in ${minutes} minute${minutes > 1 ? "s" : ""}`;
    }

    return "Expires soon";
  }

  get hasAccounts() {
    return this.accounts.length > 0;
  }

  get isLoggedIn() {
    return this.activeAccount !== null;
  }

  get activeMinecraftProfile() {
    return this.activeAccount?.minecraft_profile ?? null;
  }

  async destroy() {
    this.unlisten?.();
    this.unlisten = null;
    this.accounts = [];
    this.activeAccount = null;
    this.loaded = false;
  }
}
