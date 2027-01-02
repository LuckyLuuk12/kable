<!-- @component
NotificationContainer - Container for displaying active notifications

Displays all active notifications in a stacked layout in the top-right corner.
Automatically manages notification lifecycle and transitions.
-->
<script lang="ts">
import { app } from "#lib";
import NotificationToast from "./NotificationToast.svelte";
</script>

<div class="notification-container">
  {#each app.notificationService.notifications as notification (notification.id)}
    <NotificationToast {notification} />
  {/each}
</div>

<style lang="scss">
.notification-container {
  position: fixed;
  top: $space-xl;
  right: $space-xl;
  z-index: 10000;
  display: flex;
  flex-direction: column;
  gap: $space-md;
  pointer-events: none;

  > :global(*) {
    pointer-events: auto;
  }
}
</style>
