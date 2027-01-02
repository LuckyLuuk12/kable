import type { Component } from "svelte";

export const MODAL_CONTEXT = Symbol();

export interface ModalContext {
  resolve(value?: unknown): void;
  dismiss(): void;
}

export interface ModalOptions {
  /** Only closes with its own buttons or Escape, and not by clicking next to it. */
  isPersistent?: boolean;
}

export type ModalInstance = {
  id: string;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  component: Component<any>;
  props: Record<string, unknown>;
  isPersistent: boolean;
  resolve: (value: unknown) => void;
};
