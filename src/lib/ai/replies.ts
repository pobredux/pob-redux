import type { ModelMessage } from "ai";

/** The SDK answers a call it cannot match to a tool, and the chat loop answers every call, so its copy would be a second result. */
export const withoutSdkResults = (messages: ModelMessage[]): ModelMessage[] => messages.filter((message) => message.role !== "tool");
