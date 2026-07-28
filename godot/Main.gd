extends Node2D
## Minimal shell around the Rust engine: draws the province map recoloured by
## owner, advances the simulation, and lets you click a province to inspect it.
## This is the seam the fuller UI (the CLI `play` panels) will be built out from.
##
## Controls:
##   SPACE / Advance .. advance one seasonal tick
##   Auto-run ......... advance continuously; Speed sets the interval
##   left click ....... select a province (inspect panel, right)
##   left drag ........ pan
##   mouse wheel ...... zoom

# data/ lives one level above this Godot project. The Rust side takes real
# filesystem paths (it calls std::fs), so everything is globalized before it
# crosses the boundary.
const DATA_DIR := "res://../data"
const PROVINCES_PNG := "res://../data/map/provinces.png"

# Inverse of the map tool's colouring multiply (0x9E3779) mod 2^24. Recovers a
# province's index from its raster colour, exactly as world_map.gdshader does.
const COLOUR_INVERSE := 0xB382C9
const CLICK_SLOP := 6.0   # px of drag below which a release counts as a click
const ZOOM_STEP := 1.15   # per wheel notch
const MIN_ZOOM := 0.05
const MAX_ZOOM := 8.0

# Auto-run interval per speed setting (Slow / Normal / Fast), in seconds.
const SPEED_INTERVALS := [1.2, 0.6, 0.25]

var sim: ColoniesSim
var map_sprite: Sprite2D
var mat: ShaderMaterial
var pal_tex: ImageTexture
var raster_img: Image        # kept for CPU pixel-picking
var camera: Camera2D
var hud: Label
var info_panel: PanelContainer
var info: Label
var feed: RichTextLabel
var auto_toggle: CheckButton
var speed: OptionButton
var auto_timer: Timer

var dragging := false
var drag_distance := 0.0
var selected_index := -1


func _ready() -> void:
	sim = ColoniesSim.new()
	add_child(sim)

	var data_abs := ProjectSettings.globalize_path(DATA_DIR)
	if not sim.new_campaign(data_abs, GameConfig.campaign_seed):
		push_error("Could not start campaign from %s — is data/ present and the library built?" % data_abs)
		return

	_build_map()
	_build_camera()
	_build_ui()
	_rebuild_palette()
	_update_hud()


func _build_map() -> void:
	# Load the raster straight off disk so it reaches the GPU uncompressed and
	# unfiltered — both shader and picker key on exact pixel colours.
	var png_abs := ProjectSettings.globalize_path(PROVINCES_PNG)
	raster_img = Image.new()
	if raster_img.load(png_abs) != OK:
		push_error("Could not load province raster at %s" % png_abs)
		return
	var tex := ImageTexture.create_from_image(raster_img)

	map_sprite = Sprite2D.new()
	map_sprite.texture = tex
	map_sprite.centered = false
	map_sprite.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST

	mat = ShaderMaterial.new()
	mat.shader = load("res://shaders/world_map.gdshader")
	mat.set_shader_parameter("selected_index", -1)
	map_sprite.material = mat
	add_child(map_sprite)


func _build_camera() -> void:
	camera = Camera2D.new()
	add_child(camera)
	camera.make_current()
	if map_sprite and map_sprite.texture:
		var map_size := Vector2(map_sprite.texture.get_size())
		camera.position = map_size * 0.5
		# Fit the whole map to the window, with a little margin, rather than a
		# fixed zoom that leaves it a small rectangle in a big viewport.
		var vp := get_viewport_rect().size
		var fit := minf(vp.x / map_size.x, vp.y / map_size.y)
		camera.zoom = Vector2(fit, fit) * 0.98


func _build_ui() -> void:
	var layer := CanvasLayer.new()
	add_child(layer)

	hud = Label.new()
	hud.position = Vector2(16, 12)
	# A Control defaults to eating mouse events over its rect — that would
	# swallow wheel-zoom and clicks wherever the HUD text sits. Let them pass.
	hud.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_outline(hud)
	layer.add_child(hud)

	info_panel = PanelContainer.new()
	layer.add_child(info_panel)
	info_panel.set_anchors_preset(Control.PRESET_TOP_RIGHT)
	info_panel.offset_top = 12
	info_panel.offset_right = -12
	info_panel.visible = false
	info = Label.new()
	info.custom_minimum_size = Vector2(320, 0)
	info.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	info.mouse_filter = Control.MOUSE_FILTER_IGNORE
	info_panel.add_child(info)

	# ── Event feed (bottom-left) — the engine's per-tick narrative ──────────
	var feed_panel := PanelContainer.new()
	layer.add_child(feed_panel)
	feed_panel.set_anchors_preset(Control.PRESET_BOTTOM_LEFT)
	feed_panel.offset_left = 12
	feed_panel.offset_right = 552
	feed_panel.offset_top = -224
	feed_panel.offset_bottom = -52
	feed = RichTextLabel.new()
	feed.bbcode_enabled = true
	feed.scroll_following = true
	feed.custom_minimum_size = Vector2(528, 160)
	feed.append_text("[i]The world turns. Advance to begin.[/i]\n")
	feed_panel.add_child(feed)

	# ── Turn controls (bottom-left, under the feed) ─────────────────────────
	var bar := HBoxContainer.new()
	layer.add_child(bar)
	bar.set_anchors_preset(Control.PRESET_BOTTOM_LEFT)
	bar.offset_left = 12
	bar.offset_bottom = -12
	bar.grow_vertical = Control.GROW_DIRECTION_BEGIN
	bar.add_theme_constant_override("separation", 8)

	var advance_btn := Button.new()
	advance_btn.text = "Advance"
	advance_btn.pressed.connect(_advance)
	bar.add_child(advance_btn)

	auto_toggle = CheckButton.new()
	auto_toggle.text = "Auto-run"
	auto_toggle.toggled.connect(_on_auto_toggled)
	bar.add_child(auto_toggle)

	var speed_label := Label.new()
	speed_label.text = "  Speed"
	bar.add_child(speed_label)
	speed = OptionButton.new()
	speed.add_item("Slow")
	speed.add_item("Normal")
	speed.add_item("Fast")
	speed.selected = 1
	speed.item_selected.connect(_on_speed_selected)
	bar.add_child(speed)

	auto_timer = Timer.new()
	auto_timer.one_shot = false
	auto_timer.wait_time = SPEED_INTERVALS[speed.selected]
	auto_timer.timeout.connect(_advance)
	add_child(auto_timer)


func _outline(label: Label) -> void:
	label.add_theme_color_override("font_color", Color.WHITE)
	label.add_theme_color_override("font_outline_color", Color.BLACK)
	label.add_theme_constant_override("outline_size", 4)


## Rebuild the owner palette texture from the engine and hand it to the shader.
func _rebuild_palette() -> void:
	if sim == null or mat == null:
		return
	var n: int = sim.province_count_total()
	if n <= 0:
		return
	var bytes: PackedByteArray = sim.owner_palette()
	var img := Image.create_from_data(n, 1, false, Image.FORMAT_RGBA8, bytes)
	if pal_tex == null:
		pal_tex = ImageTexture.create_from_image(img)
		mat.set_shader_parameter("palette", pal_tex)
		mat.set_shader_parameter("province_count", n)
	else:
		pal_tex.update(img)


func _update_hud() -> void:
	if hud == null or sim == null:
		return
	var world = JSON.parse_string(sim.world_snapshot_json())
	if world == null or typeof(world) != TYPE_DICTIONARY:
		hud.text = "no campaign"
		return
	var lines := PackedStringArray()
	lines.append("%s %d   ·   wars: %d   ·   click a province to inspect" % [
		world["season"], int(world["year"]), int(world["active_wars"])])
	# Five largest powers by province count.
	var factions: Array = world["factions"]
	factions.sort_custom(func(a, b): return int(a["provinces"]) > int(b["provinces"]))
	for i in range(min(5, factions.size())):
		var f: Dictionary = factions[i]
		lines.append("  %-22s %2d prov   %8.0f gold" % [f["name"], int(f["provinces"]), float(f["treasury"])])
	hud.text = "\n".join(lines)


## Advance one tick and refresh everything. Shared by SPACE, the Advance button
## and the auto-run timer.
func _advance() -> void:
	if sim == null:
		return
	var res = JSON.parse_string(sim.advance_tick())
	if res == null or typeof(res) != TYPE_DICTIONARY:
		_set_auto(false) # no campaign / failed — don't spin the timer
		return
	_rebuild_palette()
	_update_hud()
	if selected_index >= 0:
		_show_province(selected_index) # keep the open inspect panel current
	_append_feed(res)


## Append a tick's narrative to the feed. Quiet ticks (no log, no events) are
## skipped so auto-run doesn't flood it — the HUD date still shows time passing.
func _append_feed(res: Dictionary) -> void:
	var log_lines: Array = res.get("log", [])
	var events: Array = res.get("events", [])
	if log_lines.is_empty() and events.is_empty():
		return
	feed.append_text("\n[b]%s %d[/b]\n" % [res["season"], int(res["year"])])
	for line in log_lines:
		feed.append_text("  %s\n" % str(line))
	for e in events:
		feed.append_text("  * %s\n" % str(e).replace("_", " "))


func _on_auto_toggled(on: bool) -> void:
	if on:
		auto_timer.wait_time = SPEED_INTERVALS[speed.selected]
		auto_timer.start()
	else:
		auto_timer.stop()


func _on_speed_selected(index: int) -> void:
	auto_timer.wait_time = SPEED_INTERVALS[index]


## Set the auto-run state in code; flipping the toggle drives the timer.
func _set_auto(on: bool) -> void:
	if auto_toggle:
		auto_toggle.button_pressed = on


## Resolve a world-space position to a province index via the raster, then show
## its detail. Sets the shader's selected_index for the highlight.
func _pick_at(world_pos: Vector2) -> void:
	if raster_img == null:
		return
	var px := int(floor(world_pos.x))
	var py := int(floor(world_pos.y))
	if px < 0 or py < 0 or px >= raster_img.get_width() or py >= raster_img.get_height():
		return
	var col := raster_img.get_pixel(px, py)
	var r := int(round(col.r * 255.0))
	var g := int(round(col.g * 255.0))
	var b := int(round(col.b * 255.0))
	var c := (r << 16) | (g << 8) | b
	if c == 0:
		_clear_selection()
		return
	var idx := (c * COLOUR_INVERSE) & 0xFFFFFF # idx = province_index + 1
	selected_index = idx - 1
	mat.set_shader_parameter("selected_index", selected_index)
	_show_province(selected_index)


func _clear_selection() -> void:
	selected_index = -1
	mat.set_shader_parameter("selected_index", -1)
	info_panel.visible = false


func _show_province(index: int) -> void:
	var d = JSON.parse_string(sim.province_json(index))
	if d == null or typeof(d) != TYPE_DICTIONARY:
		_clear_selection()
		return
	info.text = _format_province(d)
	info_panel.visible = true


func _format_province(d: Dictionary) -> String:
	var lines := PackedStringArray()
	lines.append("%s  (%s)" % [d["name"], d["id"]])
	var owner = d["controller"]
	if owner == null:
		lines.append("Unclaimed frontier")
	else:
		var line := "Owner: %s" % owner
		if d["occupier"] != null:
			line += "   (occupied by %s)" % d["occupier"]
		lines.append(line)
	lines.append("%s · %s · %s" % [d["governance"], d["terrain"], d["climate"]])
	lines.append("Pop %sk   Dev %d/5   Fort %d   Garrison %d" % [
		str(d["population_k"]), int(d["development"]), int(d["fortification"]), int(d["garrison"])])
	lines.append("Loyalty %.2f   Grievance %.2f   Enl %.2f" % [
		float(d["loyalty"]), float(d["grievance"]), float(d["enlightenment"])])
	lines.append("Faith: %s" % d["faith"])
	var towns: Array = d["towns"]
	if not towns.is_empty():
		lines.append("Towns:")
		for t in towns:
			var tags := PackedStringArray()
			if t["trade"] != null:
				tags.append(str(t["trade"]))
			if t["port_kind"] != null:
				tags.append(str(t["port_kind"]).to_lower())
			elif t["port"]:
				tags.append("port")
			if not t["developed"]:
				tags.append("undeveloped")
			var extra := ""
			if not tags.is_empty():
				extra = "  [%s]" % ", ".join(tags)
			lines.append("  - %s%s" % [t["name"], extra])
	return "\n".join(lines)


## Multiply the zoom, clamped, keeping the point under `anchor_world` fixed on
## screen (so wheel-zoom homes in on the cursor).
func _apply_zoom(factor: float, anchor_world: Vector2) -> void:
	var target := clampf(camera.zoom.x * factor, MIN_ZOOM, MAX_ZOOM)
	camera.zoom = Vector2(target, target)
	# get_global_mouse_position() re-reads through the new zoom; keep it put.
	camera.position += anchor_world - get_global_mouse_position()


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed:
		match event.keycode:
			KEY_SPACE:
				_advance()
			KEY_EQUAL, KEY_KP_ADD: # '=' / '+' — zoom toward the cursor
				_apply_zoom(ZOOM_STEP, get_global_mouse_position())
			KEY_MINUS, KEY_KP_SUBTRACT:
				_apply_zoom(1.0 / ZOOM_STEP, get_global_mouse_position())
	elif event is InputEventMouseButton:
		if event.button_index == MOUSE_BUTTON_WHEEL_UP and event.pressed:
			_apply_zoom(ZOOM_STEP, get_global_mouse_position())
		elif event.button_index == MOUSE_BUTTON_WHEEL_DOWN and event.pressed:
			_apply_zoom(1.0 / ZOOM_STEP, get_global_mouse_position())
		elif event.button_index == MOUSE_BUTTON_LEFT:
			if event.pressed:
				dragging = true
				drag_distance = 0.0
			else:
				dragging = false
				if drag_distance < CLICK_SLOP:
					_pick_at(get_global_mouse_position())
	elif event is InputEventMouseMotion and dragging:
		drag_distance += event.relative.length()
		camera.position -= event.relative / camera.zoom
