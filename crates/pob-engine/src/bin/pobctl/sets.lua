return (function()
	local build = launch.main.modes["BUILD"]
	local out = {}
	local function add(method, key, order, active)
		for _, id in ipairs(order) do
			if id ~= active then
				out[#out + 1] = { method, { [key] = id } }
				out[#out + 1] = { method, { [key] = active } }
				return
			end
		end
	end
	local specs = {}
	for i in ipairs(build.treeTab.specList) do specs[i] = i end
	add("select_spec", "index", specs, build.treeTab.activeSpec)
	add("select_item_set", "id", build.itemsTab.itemSetOrderList, build.itemsTab.activeItemSetId)
	add("select_skill_set", "id", build.skillsTab.skillSetOrderList, build.skillsTab.activeSkillSetId)
	add("select_config_set", "id", build.configTab.configSetOrderList, build.configTab.activeConfigSetId)
	local groups = {}
	for i, group in ipairs(build.skillsTab.socketGroupList) do
		if group.enabled then groups[#groups + 1] = i end
	end
	add("set_main_skill", "index", groups, build.mainSocketGroup)
	return out
end)()
