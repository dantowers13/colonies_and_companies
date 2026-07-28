extends Node2D
## Minimal shell around the Rust engine: draws the province map recoloured by
## owner, advances the simulation, and shows a small HUD. This is the seam the
## fuller UI (the CLI `play` panels) will be built out from.
##
## Controls:  SPACE = advance one tick   ·   mouse wheel = zoom   ·   drag = pan

# data/ lives one level above this Godot project. The Rust side takes real
# filesystem paths (it calls std::fs), so everything is globalized before it
# crosses the boundary.
const DATA_DIR := "res://../data"
const PROVINCES_PNG := "res://../data/map/provinces.png"
const SEED := 42

var sim: ColoniesSim
var map_sprite: Sprite2D
var mat: ShaderMaterial
var pal_tex: ImageTexture
var hud: Label
var camera: Camera2D
var dragging := false


func _ready() -> void:
	sim = ColoniesSim.new()
	add_child(sim)

	var data_abs := ProjectSettings.globalize_path(DATA_DIR)
	if not sim.new_campaign(data_abs, SEED):
		push_error("Could not start campaign from %s — is the data/ dir present and the library built?" % data_abs)
		return

	_build_map()
	_build_camera()
	_build_hud()
	_rebuild_palette()
	_update_hud()


func _build_map() -> void:
	# Load the raster straight off disk so it reaches the GPU uncompressed and
	# unfiltered — the shader keys on exact pixel colours.
	var png_abs := ProjectSettings.globalize_path(PROVINCES_PNG)
	var img := Image.new()
	if img.load(png_abs) != OK:
		push_error("Could not load province raster at %s" % png_abs)
		return
	var tex := ImageTexture.create_from_image(img)

	map_sprite = Sprite2D.new()
	map_sprite.texture = tex
	map_sprite.centered = false
	map_sprite.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST

	mat = ShaderMaterial.new()
	mat.shader = load("res://shaders/world_map.gdshader")
	map_sprite.material = mat
	add_child(map_sprite)


func _build_camera() -> void:
	camera = Camera2D.new()
	if map_sprite and map_sprite.texture:
		camera.position = map_sprite.texture.get_size() * 0.5
	# Start zoomed out enough to see the 8192-wide map.
	camera.zoom = Vector2(0.12, 0.12)
	add_child(camera)
	camera.make_current()


func _build_hud() -> void:
	var layer := CanvasLayer.new()
	add_child(layer)
	hud = Label.new()
	hud.position = Vector2(16, 12)
	hud.add_theme_color_override("font_color", Color.WHITE)
	hud.add_theme_color_override("font_outline_color", Color.BLACK)
	hud.add_theme_constant_override("outline_size", 4)
	layer.add_child(hud)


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
	lines.append("%s %d   ·   wars: %d   ·   [SPACE] advance" % [
		world["season"], int(world["year"]), int(world["active_wars"])])
	# Five largest powers by province count.
	var factions: Array = world["factions"]
	factions.sort_custom(func(a, b): return int(a["provinces"]) > int(b["provinces"]))
	for i in range(min(5, factions.size())):
		var f: Dictionary = factions[i]
		lines.append("  %-22s %2d prov   %8.0f gold" % [f["name"], int(f["provinces"]), float(f["treasury"])])
	hud.text = "\n".join(lines)


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and event.keycode == KEY_SPACE:
		if sim.advance_tick():
			_rebuild_palette()
			_update_hud()
	elif event is InputEventMouseButton:
		if event.button_index == MOUSE_BUTTON_WHEEL_UP and event.pressed:
			camera.zoom *= 1.15
		elif event.button_index == MOUSE_BUTTON_WHEEL_DOWN and event.pressed:
			camera.zoom *= 0.87
		elif event.button_index == MOUSE_BUTTON_LEFT:
			dragging = event.pressed
	elif event is InputEventMouseMotion and dragging:
		camera.position -= event.relative / camera.zoom
