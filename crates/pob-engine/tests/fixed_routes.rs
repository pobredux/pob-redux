use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig, Game};
use redux_core::parse_build_xml;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

/// Takes every passive within four points of the start, in the given order of ids, then lists every route.
const GROWN: &str = r#"(function(descending, fixed)
	local B = __bridge
	B.new_build({ name = "Routes", level = 90 })
	local spec = launch.main.modes.BUILD.spec
	for distance = 1, 4 do
		local ids = {}
		for id, node in pairs(spec.nodes) do
			if node.path and not node.alloc and node.pathDist == 1 and not node.ascendancyName and node.type ~= "Mastery" then ids[#ids + 1] = id end
		end
		table.sort(ids, function(a, b) if descending then a, b = b, a end return a < b end)
		for _, id in ipairs(ids) do B.tree_click({ id = id, attribute = 1 }) end
	end
	B.fixed_routes({ on = fixed })
	local routes = {}
	for id, node in pairs(spec.nodes) do
		if node.path and not node.alloc and node.pathDist > 0 then
			local path = {}
			for i, step in ipairs(node.path) do path[i] = step.id end
			routes[tostring(id)] = path
		end
	end
	B.fixed_routes({ on = false })
	return routes
end)"#;

fn picks_one_route(game: Game, pob_root: PathBuf) {
    let user_dir = std::env::temp_dir().join(format!("pob-redux-routes-{}", game.id()));
    let engine = Engine::boot(EngineConfig { pob_root: pob_root.clone(), user_dir, cache_dir: None, data_dir: None }).unwrap();
    let routes = |descending: bool, fixed: bool| engine.eval(&format!("return {GROWN}({descending}, {fixed})")).unwrap();
    let (up, down) = (routes(false, true), routes(true, true));
    assert!(up.as_object().unwrap().len() > 1000);
    assert_eq!(up, down, "the order of the clicks decides a route");
    let own = routes(false, false);
    let length = |route: &Value| route.as_array().unwrap().len();
    let lengths = |routes: &Value| routes.as_object().unwrap().iter().map(|(id, route)| (id.clone(), length(route))).collect::<Vec<_>>();
    assert_eq!(lengths(&own), lengths(&up));
    assert_ne!(own, up, "no equally short routes to choose from");

    let xml = engine.call("save_build_xml", &json!({})).unwrap();
    let build = parse_build_xml(xml["xml"].as_str().unwrap()).unwrap();
    let native = ReduxEngine::boot_from_pob_root(game, &pob_root).unwrap();
    let native = native.routes(&build).unwrap();
    for (id, route) in up.as_object().unwrap() {
        assert_eq!(json!(native.path(id.parse().unwrap())), *route, "{id}");
    }
}

#[test]
fn equally_short_routes_have_one_winner_in_both_games() {
    for (game, var, dir) in [(Game::Poe2, "POB_ROOT", "pob"), (Game::Poe1, "POB_ROOT_POE1", "pob1")] {
        let root = std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(dir));
        if root.join("Launch.lua").is_file() {
            picks_one_route(game, root);
        } else {
            eprintln!("skipping {dir}: run pob-sync or set {var}");
        }
    }
}
