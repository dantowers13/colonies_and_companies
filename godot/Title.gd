extends Control
## The title screen. Choose a seed and start the campaign — which just sets
## GameConfig and switches to main.tscn, where Main.gd runs new_campaign.

var seed_spin: SpinBox


func _ready() -> void:
	set_anchors_preset(Control.PRESET_FULL_RECT)

	var bg := ColorRect.new()
	bg.color = Color(0.06, 0.07, 0.10)
	bg.set_anchors_preset(Control.PRESET_FULL_RECT)
	bg.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(bg)

	var center := CenterContainer.new()
	center.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(center)

	var vb := VBoxContainer.new()
	vb.alignment = BoxContainer.ALIGNMENT_CENTER
	vb.add_theme_constant_override("separation", 18)
	center.add_child(vb)

	var title := Label.new()
	title.text = "Colonies & Companies"
	title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	title.add_theme_font_size_override("font_size", 52)
	vb.add_child(title)

	var subtitle := Label.new()
	subtitle.text = "An eighteenth-century grand strategy — 1680 to 1820"
	subtitle.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	subtitle.add_theme_color_override("font_color", Color(0.7, 0.72, 0.78))
	vb.add_child(subtitle)

	vb.add_child(_spacer(16))

	# Seed row.
	var seed_row := HBoxContainer.new()
	seed_row.alignment = BoxContainer.ALIGNMENT_CENTER
	seed_row.add_theme_constant_override("separation", 10)
	var seed_label := Label.new()
	seed_label.text = "Seed"
	seed_row.add_child(seed_label)
	seed_spin = SpinBox.new()
	seed_spin.min_value = 0
	seed_spin.max_value = 1_000_000_000
	seed_spin.step = 1
	seed_spin.value = GameConfig.campaign_seed
	seed_spin.custom_minimum_size = Vector2(160, 0)
	seed_row.add_child(seed_spin)
	vb.add_child(seed_row)

	vb.add_child(_spacer(8))

	var start := Button.new()
	start.text = "Start Campaign"
	start.custom_minimum_size = Vector2(240, 44)
	start.pressed.connect(_on_start)
	vb.add_child(start)

	var quit := Button.new()
	quit.text = "Quit"
	quit.custom_minimum_size = Vector2(240, 36)
	quit.pressed.connect(func(): get_tree().quit())
	vb.add_child(quit)


func _spacer(h: int) -> Control:
	var s := Control.new()
	s.custom_minimum_size = Vector2(0, h)
	return s


func _on_start() -> void:
	GameConfig.campaign_seed = int(seed_spin.value)
	get_tree().change_scene_to_file("res://main.tscn")
