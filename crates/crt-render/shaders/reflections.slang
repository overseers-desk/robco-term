// Only the final composite sees the room. Alpha distinguishes the
// moulding, which catches diffuse spill but cannot form a mirror image.
vec3 onGlass(vec3 glass, vec3 spill, float frameAlpha) {
    return mix(glass, spill * (0.6 + frameAlpha), smoothstep(0.30, 0.62, frameAlpha));
}

// Fine dust suspended in two depths of the shaft of light. The pressure
// wave displaces the air, then the grains settle under gravity.
float motes(vec2 p, float t, float shock, float depth) {
    vec2 drift = vec2(0.008 * t - 0.045 * (1.0 - exp(-3.0 * shock)),
                      0.013 * t - 0.032 * shock * exp(-shock));
    vec2 cell = (p - drift * depth) * 21.0 / depth;
    vec4 seed = textureLod(NoiseSource, (floor(cell) + 0.5) / 512.0, 0.0);
    vec2 centre = 0.2 + 0.6 * seed.xy + 0.09 * sin(t + 6.28 * seed.zw);
    vec2 d = fract(cell) - centre;
    return exp(-dot(d, d) * 420.0) * smoothstep(0.68, 1.0, seed.z);
}

// A flash outside the motel. Only reflected light reaches the observer.
// The source is far off to the right, behind the operator.
vec3 mojave(vec2 room, float light, float t, float edge, float frameAlpha) {
    vec2 fromWindow = (room - vec2(0.79, 0.26)) * vec2(1.78, 1.0);
    float glare = exp(-3.8 * dot(fromWindow, fromWindow));
    vec2 p = room * vec2(1.78, 1.0);
    float shock = max(t - 4.6, 0.0);
    float dust = motes(p, t, shock, 1.0) + motes(p, t, shock, 1.8);
    light += dust * (0.12 + 0.5 * glare);

    // The white glint dies quickly. Indirect light lingers, cooling from
    // straw to copper. The dim wall disappears before the window does.
    float white = exp(-3.6 * max(t - 0.14, 0.0));
    float tail = exp(-0.19 * t) * (1.0 - smoothstep(5.2, 10.0, t));
    vec3 tint = mix(vec3(1.0, 0.26, 0.055), vec3(1.0, 0.73, 0.38), exp(-0.41 * t));
    vec3 glow = tint * tail * 0.61 + vec3(0.35, 0.44, 0.64) * white;
    float glass = (light * (0.58 + 0.30 * edge) + 0.14 * glare);
    glass += white * (0.085 + 0.24 * glare);
    float spill = 0.024 + 0.13 * glare;
    return glow * smoothstep(0.0, 0.14, t) * onGlass(vec3(glass), vec3(spill), frameAlpha);
}

// The street is several floors below the window. Travel shifts the broad
// ceiling wash and the much narrower glints on wet glass at different rates.
// The two lamps turn together, half a rotation apart.
vec3 patrol(vec2 room, float light, float t, float edge, float frameAlpha) {
    float travel = t - 3.5;
    float range = 1.0 / (1.0 + 0.39 * travel * travel);
    float envelope = range * smoothstep(0.0, 1.25, t) * (1.0 - smoothstep(5.5, 7.0, t));
    float bearing = atan(travel * 0.82);
    float pane = smoothstep(0.61, 0.68, room.x);
    float ceiling = 1.0 - smoothstep(0.02, 0.34, room.y);
    float x = room.x + (room.y - 0.5) * 0.15;
    float phase = t * 5.3 - bearing - x * 2.8;
    float turn = sin(phase);
    float red = max(turn, 0.0);
    float blue = max(-turn, 0.0);
    vec3 lamps = vec3(1.0, 0.065, 0.055) * (0.14 + red * red)
               + vec3(0.085, 0.32, 1.0) * (0.10 + blue * blue);
    // The light below the sill picks out individual beads on its way past.
    float windowX = room.x - (0.81 + 0.18 * bearing);
    float wet = pane * exp(-85.0 * windowX * windowX);
    float beads = smoothstep(0.35, 0.95, light);
    float shine = wet * (beads + 0.16 * room.y);
    float bounce = ceiling * exp(-9.0 * pow(abs(x - 0.48 - 0.31 * bearing), 2.0));
    vec3 city = vec3(0.045, 0.18, 0.22) * light;
    vec3 glass = city + lamps * (light * (0.52 + 0.22 * edge + 0.44 * bounce)
                               + 0.34 * shine + 0.09 * bounce);
    vec3 spill = lamps * (0.025 + 0.10 * wet + 0.06 * bounce);
    return envelope * onGlass(glass, spill, frameAlpha);
}

// Three revolutions of a warning lamp. Reflections travel across the wet
// floor and the curved pipes before the lamp looks through the open door.
vec3 breach(vec2 room, float light, float t, float edge, float frameAlpha) {
    const float tau = 6.2831853;
    float phase = tau * (t / 3.0 - 0.5);
    vec2 lamp = (room - vec2(0.765, 0.35)) * vec2(1.78, 1.0);
    float floorMask = smoothstep(0.67, 0.87, room.y);
    float angle = atan(lamp.x * 1.4, 0.56 + abs(lamp.y)) + 0.21 * floorMask;
    float alignment = max(0.0, cos(phase - angle));
    float beam = pow(alignment, 8.0);
    float direct = pow(max(0.0, cos(phase)), 16.0);
    float glare = exp(-12.0 * dot(lamp, lamp));
    float specular = smoothstep(0.52, 1.0, light);
    float dust = motes(room * vec2(1.78, 1.0), t, 0.0, 1.3);
    float scatter = direct * (glare * (0.31 + dust * 0.48) + light * 0.21);
    // A little light returns from the opposite wall while the beam faces
    // away. The relay cuts that spill at the end of the last turn.
    float fill = 0.105 + 0.13 * direct;
    float level = light * (fill + (0.39 + 0.22 * edge) * beam)
                + specular * beam * beam * 0.28 + scatter;
    vec3 amber = vec3(1.0, 0.43, 0.065);
    vec3 glass = amber * level + vec3(0.22, 0.34, 0.22) * direct * glare * light;
    vec3 spill = amber * (0.02 + 0.10 * beam + 0.055 * direct);
    float relay = smoothstep(0.0, 0.32, t) * (1.0 - smoothstep(8.86, 9.0, t));
    return relay * onGlass(glass, spill, frameAlpha);
}

vec3 reflection(vec2 uv, vec2 kick, float frameAlpha) {
    // Reflected rays turn twice as far as the glass normal. Keep the
    // operator centred when a narrow terminal crops the sides of the room.
    float aspect = params_push.OriginalSize.x / params_push.OriginalSize.y;
    vec2 scale = vec2(aspect * 0.5625, 1.0);
    scale /= max(scale.x, scale.y);
    vec2 room = 0.5 + (uv - 0.5 + 2.0 * bend(uv) + 2.0 * kick) * scale * 0.91;
    // A weak second return from the rear surface of the thick faceplate.
    vec3 maps = mix(texture(ReflectionRooms, room).rgb,
                    texture(ReflectionRooms, room + (uv - 0.5) * 0.024).rgb, 0.14);
    float edge = 1.0 - smoothstep(0.34, 0.70, length(uv - 0.5));
    float t = global.ReflectionSeconds;
    if (global.ReflectionRoom == 1.0) return mojave(room, maps.r, t, edge, frameAlpha);
    if (global.ReflectionRoom == 2.0) return patrol(room, maps.g, t, edge, frameAlpha);
    return breach(room, maps.b, t, edge, frameAlpha);
}
