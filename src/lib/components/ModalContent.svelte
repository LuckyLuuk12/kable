<!-- @component
ModalContent - renders one modal of ModalHost and gives it the context to close itself.

A component of its own, because a context can only be set reliably while a component is being created.
-->
<script lang="ts">
import { app } from "#lib";
import { MODAL_CONTEXT, type ModalContext, type ModalInstance } from "#lib/utils/modal.js";
import { setContext } from "svelte";

let { instance }: { instance: ModalInstance } = $props();

setContext<ModalContext>(MODAL_CONTEXT, {
  resolve: (value) => app.resolve(instance.id, value),
  dismiss: () => app.dismiss(instance.id),
});
</script>

<instance.component {...instance.props} />
