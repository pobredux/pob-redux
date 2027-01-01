import { strict as assert } from "node:assert";
import { test } from "node:test";
import { isStepCount, streamText, type ModelMessage } from "ai";
import { MockLanguageModelV4, simulateReadableStream } from "ai/test";
import { withoutSdkResults } from "./replies";
import { FIND_TOOLS_DEF, toToolSet } from "./tools";

const usage = { inputTokens: { total: 1, noCache: 1, cacheRead: 0, cacheWrite: 0 }, outputTokens: { total: 1, text: 1, reasoning: 0 } };

function modelCalling(...names: string[]) {
  const chunks = [
    { type: "stream-start", warnings: [] },
    ...names.map((toolName, i) => ({ type: "tool-call", toolCallId: `c${i}`, toolName, input: "{}" })),
    { type: "finish", finishReason: { unified: "tool-calls", raw: "tool_calls" }, usage },
  ];
  return new MockLanguageModelV4({ doStream: async () => ({ stream: simulateReadableStream({ chunks: chunks as never }) }) });
}

async function ask(model: MockLanguageModelV4, messages: ModelMessage[]) {
  const result = streamText({ model, tools: toToolSet([FIND_TOOLS_DEF]), stopWhen: isStepCount(1), messages });
  for await (const _ of result.fullStream) {
    // drain
  }
  return result;
}

test("each call gets one result, also when the model was not offered the tool", async () => {
  const model = modelCalling("find_tools", "get_stats");
  const history: ModelMessage[] = [{ role: "user", content: "hi" }];
  const first = await ask(model, history);
  const replies = await first.responseMessages;
  assert.ok(replies.some((message) => message.role === "tool"), "the SDK no longer answers unknown calls, so the filter can go");
  history.push(...withoutSdkResults(replies), {
    role: "tool",
    content: (await first.toolCalls).map((call) => ({ type: "tool-result", toolCallId: call.toolCallId, toolName: call.toolName, output: { type: "text", value: "ours" } })),
  });
  await ask(model, history);

  const sent = model.doStreamCalls[1].prompt;
  const results = sent.flatMap((message) => (message.role === "tool" ? message.content : []));
  assert.deepEqual(results.map((part) => part.type === "tool-result" && [part.toolCallId, part.output]), [
    ["c0", { type: "text", value: "ours" }],
    ["c1", { type: "text", value: "ours" }],
  ]);
  const calls = sent.flatMap((message) => (message.role === "assistant" ? message.content.filter((part) => part.type === "tool-call") : []));
  assert.equal(calls.length, 2);
});
