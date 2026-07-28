// Recolours the province raster by each province's current owner.
//
// TEXTURE is data/map/provinces.png, where every province is a flat colour
// given by  colour(index) = ((index+1) * 0x9E3779) & 0xFFFFFF,  index being the
// province's alphabetical rank. That multiply is a bijection mod 2^24, so we
// recover the index in-shader with the modular inverse (0xB382C9) using exact
// uint arithmetic — no separate ID texture. The recovered index addresses the
// `palette` texture (one texel per province, uploaded each tick by the sim).
//
// REQUIREMENTS:
//   * The node showing this material must use nearest texture filtering, or the
//     GPU will blend province colours at borders and the key will be wrong.
//   * provinces.png must reach the GPU uncompressed (load it with
//     Image.load_from_file, as Main.gd does) — VRAM/lossy compression would
//     corrupt the colour keys.

shader_type canvas_item;

uniform sampler2D palette : filter_nearest, source_color;
uniform int province_count = 1;
// Province currently selected (its raster index), or -1 for none.
uniform int selected_index = -1;
// Colour drawn where the raster is black (ocean / unassigned).
uniform vec4 ocean_color : source_color = vec4(0.05, 0.09, 0.16, 1.0);

const uint COLOUR_INVERSE = 0xB382C9u; // inverse of 0x9E3779 mod 2^24

void fragment() {
	vec4 src = texture(TEXTURE, UV);
	uint r = uint(src.r * 255.0 + 0.5);
	uint g = uint(src.g * 255.0 + 0.5);
	uint b = uint(src.b * 255.0 + 0.5);
	uint c = (r << 16) | (g << 8) | b;

	if (c == 0u) {
		COLOR = ocean_color;
	} else {
		// idx = index + 1, exact because uint math wraps mod 2^32 and we mask.
		uint idx = (c * COLOUR_INVERSE) & 0xFFFFFFu;
		float u = (float(idx) - 0.5) / float(province_count); // (index+0.5)/count
		vec4 col = texture(palette, vec2(u, 0.5));
		if (int(idx) - 1 == selected_index) {
			col = mix(col, vec4(1.0, 1.0, 1.0, 1.0), 0.35); // lighten the selection
		}
		COLOR = col;
	}
}
