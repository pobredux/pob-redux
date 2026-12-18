//! What a plugin's native half (`plugins/<id>/native`) may use from the app and what it offers; the app calls every method on a blocking thread.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Game {
    Poe1,
    Poe2,
}

pub const BOTH_GAMES: &[Game] = &[Game::Poe1, Game::Poe2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// The plugin's own settings folder, created on first use.
    Config,
    /// The plugin's own folder for files it keeps, such as saved work, created on first use.
    Data,
    /// Files the plugin can download again, created on first use and deleted when it is switched off.
    Cache,
    Documents,
    Home,
}

pub trait Host: Send + Sync {
    /// The game the app is in now; it can change between two calls.
    fn game(&self) -> Game;
    /// Runs one bridge method (`lua/bridge.lua`) on the open build's engine.
    fn engine(&self, method: &str, params: Value) -> Result<Value, String>;
    fn dir(&self, dir: Dir) -> Result<PathBuf, String>;
    /// Downloads `url` to `dest`, refusing a file whose size or SHA-256 differs.
    fn download(&self, url: &str, dest: &Path, bytes: u64, sha256: &str) -> Result<(), String>;
    /// GETs `url` and returns the body, refusing an error status or a body over `max_bytes`.
    fn fetch(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>, String>;
    fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String>;
    /// Sends `<plugin id>:<event>` to every window.
    fn emit(&self, event: &str, payload: Value);
}

/// An MCP tool. The app adds it to the registry while the plugin is on and the game is one of its games.
pub struct ToolSpec {
    pub name: &'static str,
    pub description: String,
    pub schema: Value,
    pub read_only: bool,
    pub idempotent: bool,
    pub open_world: bool,
    /// The in-app assistant may use it too, not only outside MCP clients.
    pub assistant: bool,
}

pub enum ToolError {
    /// Bad arguments: reported as a JSON-RPC invalid-params error.
    Invalid(String),
    /// The operation failed: reported as a tool error the model can read.
    Failed(String),
}

pub struct ToolOutput {
    pub value: Value,
    /// The call changed state that other windows show, so they re-read it.
    pub changed: bool,
}

pub struct Topic {
    pub slug: &'static str,
    pub covers: &'static str,
    pub text: &'static str,
}

pub trait Plugin: Send + Sync {
    /// The folder name under `plugins/`, and the prefix of its message keys and events.
    fn id(&self) -> &'static str;

    fn games(&self) -> &'static [Game] {
        BOTH_GAMES
    }

    /// Runs a command the plugin's frontend sends with `invoke` from `$lib/plugin-api`.
    fn command(&self, _host: &dyn Host, name: &str, _args: Value) -> Result<Value, String> {
        Err(format!("{} has no command {name}", self.id()))
    }

    fn tools(&self, _game: Game) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn call_tool(&self, _host: &dyn Host, name: &str, _args: Map<String, Value>) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Failed(format!("{} has no tool {name}", self.id())))
    }

    /// One or two sentences added to the MCP server's instructions.
    fn instructions(&self, _game: Game) -> Option<&'static str> {
        None
    }

    fn topics(&self, _game: Game) -> &'static [Topic] {
        &[]
    }

    /// The plugin's section of the assistant's guide to the app (`library/app.md`).
    fn guide(&self, _game: Game) -> Option<&'static str> {
        None
    }
}
