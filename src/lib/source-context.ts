import { m } from "$lib/paraglide/messages";

export function sourceMessage(error: unknown): string {
  const e = error instanceof Error ? error.message : String(error);
  if (e.includes("source_ninja_browser_required")) return m.source_ninja_browser_required();
  if (e.includes("source_choose_variant") || e.includes("source_unknown_variant")) return m.source_choose_variant();
  if (e.includes("source_no_export") || e.includes("has no Path of Building link")) return m.source_no_export();
  if (e.startsWith("source_invalid_url") || e.startsWith("source_unsupported")) return m.source_unsupported();
  if (e.startsWith("source_invalid_code")) return m.source_invalid_code();
  if (e.startsWith("source_too_large")) return m.source_too_large();
  if (e.startsWith("source_wrong_game")) return m.source_wrong_game();
  if (e.includes("source_tree_version")) return m.source_tree_version();
  if (e.includes("source_import_failed")) return m.source_import_failed();
  const status = e.match(/^source_http:(\d+)/)?.[1];
  return status ? m.source_http({ status }) : m.source_unavailable();
}
