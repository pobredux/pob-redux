local on = ...
local main = launch and launch.main or main
local env = main.modes.BUILD.calcsTab.mainEnv
if not on then
	for gem, effect in pairs(__shown or {}) do gem.displayEffect = effect end
	__shown = nil
	return true
end
local kept = {}
__shown = kept
local function show(effect)
	local gem = effect.srcInstance
	local shown = gem and gem.displayEffect
	if not shown or shown == effect then return end
	local first = gem.gemData and gem.gemData.grantedEffect == effect.grantedEffect
	if effect.level ~= shown.level and (first or not kept[gem]) or first then
		kept[gem] = kept[gem] or shown
		gem.displayEffect = effect
	end
end
local active = {}
for _, skill in ipairs(env.player.activeSkillList) do
	show(skill.activeEffect)
	if skill.activeEffect.srcInstance then active[skill.activeEffect.srcInstance] = true end
end
for _, skill in ipairs(env.player.activeSkillList) do
	for _, effect in ipairs(skill.effectList or {}) do
		if effect.grantedEffect.support and not active[effect.srcInstance] then show(effect) end
	end
end
return true
