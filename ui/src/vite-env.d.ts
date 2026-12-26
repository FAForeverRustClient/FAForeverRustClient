// The part of `vite/client` this project reads. The whole of it would declare
// the asset modules a second time (`assets.d.ts`).
interface ImportMeta {
  readonly env: { readonly DEV: boolean };
}
