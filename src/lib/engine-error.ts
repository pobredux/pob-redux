export class EngineError extends Error {
  constructor(method: string, text: string) {
    // Mirrors `clean_error` in `tools.rs`.
    super(text.split("\nstack traceback")[0].trim().replace(/^(lua: )*(runtime error: )*/, ""));
    this.name = "EngineError";
    // The console and the log file print `stack`, so the Lua traceback goes there.
    this.stack = `${method}: ${text}\n${this.stack}`;
  }

  /** Views show `String(e)`, so it leaves out the class name. */
  toString() {
    return this.message;
  }
}
