import { invoke } from "@tauri-apps/api/core";

/** `agent` runs the user's own coding agent; the rest go through the panel's loop. */
export type ApiKind = "agent" | "open-ai-compatible";
export type Effort = string;

export interface AgentStatus {
  installed: boolean;
  path: string | null;
  version: string | null;
  /** null when the CLI could not say. */
  signed_in: boolean | null;
  account: string | null;
  /** Signed in with an API key, so use is billed as API credit instead of the user's plan. */
  api_key: boolean;
  error: string | null;
  /** false for a switched-off CLI the app has not started. */
  checked: boolean;
}

export interface ProviderStatus {
  id: string;
  label: string;
  kind: ApiKind;
  base_url: string | null;
  default_base: string | null;
  needs_key: boolean;
  keys_url: string | null;
  has_key: boolean;
  key_hint: string | null;
  agent: AgentStatus | null;
  /** The command that signs the CLI in, run by the user in a terminal. */
  login: string | null;
  install: string | null;
  /** The vendor's install command, run in a terminal from the settings page. */
  install_command: string | null;
  ready: boolean;
}

export interface ModelInfo {
  id: string;
  label: string;
  /** Effort levels the model takes, lowest first; empty hides the selector. */
  efforts: Effort[];
  /** Current generation or one back — the UI groups these first. */
  recommended: boolean;
  /** Offers a faster service tier. */
  fast: boolean;
  /** Short provider warning or caveat shown in the picker and settings. */
  note?: string | null;
  /** True when the provider blocks this model over this integration. */
  unavailable?: boolean;
  /** Whether the model reads images; missing when the provider does not say. */
  images?: boolean;
}

export const listProviders = (refresh = false, only?: string, skip: string[] = []) =>
  invoke<ProviderStatus[]>("ai_providers", { refresh, only, skip });
export const listModels = (provider: string, refresh = false) => invoke<ModelInfo[]>("ai_models", { provider, refresh });
export const setKey = (provider: string, key: string) => invoke<void>("ai_key_set", { provider, key });
export const clearKey = (provider: string) => invoke<void>("ai_key_clear", { provider });
export const setBase = (provider: string, baseUrl: string) =>
  invoke<void>("ai_base_set", { provider, baseUrl });
export const setAgentPath = (provider: string, path: string) =>
  invoke<void>("agent_path_set", { provider, path });
export const listAssistantFolders = () => invoke<string[]>("assistant_folders_list");
export const addAssistantFolder = (path: string) => invoke<string[]>("assistant_folders_add", { path });
export const removeAssistantFolder = (path: string) => invoke<string[]>("assistant_folders_remove", { path });

/** Open a terminal running the install or sign-in command; returns the command it ran. */
export const openTerminal = (provider: string, action: "install" | "login") => invoke<string>("agent_terminal", { provider, action });

/** The saved level if the model takes it, else the nearest sensible one. */
export function clampEffort(efforts: Effort[], effort: Effort): Effort | null {
  if (!efforts.length) return null;
  if (efforts.includes(effort)) return effort;
  return efforts.includes("medium") ? "medium" : efforts[efforts.length - 1];
}
