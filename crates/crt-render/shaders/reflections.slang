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

// The two convex eyepieces catch the same lamp a little apart. Work in
// lens radii on the room map, before the glass crops or bends the view.
float maskGlint(vec2 room, float phase) {
    float rightLens = step(0.448, room.x);
    vec2 centre = vec2(mix(0.396, 0.499, rightLens), 0.448);
    vec2 lens = (room - centre) / vec2(0.035, 0.064);
    float aperture = 1.0 - smoothstep(0.78, 1.0, dot(lens, lens));
    float turn = phase + mix(0.39, 0.19, rightLens);
    float facing = pow(max(0.0, cos(turn)), 22.0);
    // A small hot arc slides along the upper glass and trails a soft wash.
    float x = 0.24 + 1.45 * sin(turn);
    vec2 arc = vec2(lens.x - x, lens.y + 0.46 - 0.39 * lens.x * lens.x);
    vec2 core = arc * vec2(3.9, 8.5);
    float shine = 0.82 * exp(-dot(core, core)) + 0.19 * exp(-4.3 * dot(arc, arc));
    return aperture * facing * shine;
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
    glass += vec3(1.0, 0.68, 0.26) * maskGlint(room, phase);
    vec3 spill = amber * (0.02 + 0.10 * beam + 0.055 * direct);
    float relay = smoothstep(0.0, 0.32, t) * (1.0 - smoothstep(8.86, 9.0, t));
    return relay * onGlass(glass, spill, frameAlpha);
}

// A finite shutter for each visit and a soft-edged footprint for moving lights.
float shutter(float t, float attack, float decay, float endTime) {
    return smoothstep(0.0, attack, t) * (1.0 - smoothstep(decay, endTime, t));
}

float spot(vec2 d) {
    return exp(-dot(d, d));
}

float pulse(float t, float onset, float rise, float fall) {
    float dt = max(0.0, t - onset);
    return smoothstep(0.0, rise, dt) * exp(-fall * max(0.0, dt - rise));
}

// Oscillation of the desk. Both the text and the reflected rays depend on
// it. Wheelsets give a continuing rumble, an impact rings down on its own.
vec2 impulse(float dt, float decay) {
    dt = max(dt, 0.0);
    return vec2(0.0028, 0.0045) * sin(vec2(29.0, 41.0) * dt) * exp(-decay * dt);
}

vec2 deskMotion(float id, float t) {
    if (id == 1.0) return impulse(t - 4.6, 4.2);
    if (id == 4.0) return 0.42 * impulse(t - 3.4, 3.1) + 0.21 * impulse(t - 6.1, 4.0);
    if (id == 5.0) {
        float joints = pow(abs(cos(2.9 * t)), 8.0);
        return shutter(t, 2.8, 6.1, 8.6) * (0.045 + 0.15 * joints) * impulse(t, 0.0);
    }
    if (id == 6.0) {
        vec2 rumble = sin(vec2(18.4, 22.1) * t) + 0.45 * sin(vec2(36.8, 31.7) * t);
        return 0.0012 * rumble * shutter(t, 3.1, 4.4, 7.8)
             + impulse(t - 2.8, 2.3) + 0.58 * impulse(t - 5.3, 3.0);
    }
    if (id == 8.0) return 0.32 * (impulse(t - 2.2, 4.2) + impulse(t - 5.0, 4.2));
    if (id == 9.0) return 0.91 * impulse(t - 6.3, 2.9);
    return vec2(0.0);
}

// RGB is returned light. The fourth component controls how much of the
// underlying picture is obscured, including the operator's silhouette.
vec4 storm(vec2 p, float light, float t, float frame) {
    float near = pulse(t, 0.77, 0.15, 2.25);
    float far = pulse(t, 4.07, 0.22, 1.68);
    float flash = near + 0.73 * far;
    float sky = spot((p - vec2(0.73 - far * 0.16, 0.23)) * vec2(4.6, 6.0));
    // Wind pushes narrow glints down the wet pane at different speeds.
    vec2 rain = vec2(p.x + p.y * 0.033, p.y);
    float drop = texture(NoiseSource, rain * vec2(0.71, 0.032) - vec2(0.0, t * 0.012)).r;
    float wet = smoothstep(0.70, 0.99, drop) * smoothstep(0.46, 0.51, p.x)
              * (1.0 - smoothstep(0.52, 0.60, p.y));
    vec3 skyLight = mix(vec3(0.54, 0.46, 1.0), vec3(0.77, 0.94, 1.0), near);
    vec3 wash = vec3(0.095, 0.19, 0.32) + flash * skyLight * (0.70 + 0.44 * sky);
    vec3 glass = wash * (light * (1.0 + wet * 0.4) + sky * flash * 0.15);
    float fade = shutter(t, 0.73, 4.9, 8.0);
    return fade * vec4(onGlass(glass, wash * (0.045 + sky * 0.16), frame), 0.56 + 0.41 * flash);
}

vec4 express(vec2 p, float light, float t, float frame) {
    // The railway climbs to the right. Each group of windows goes dark
    // at the coupling, while their diffuse bounce travels along the wall.
    float y = p.y + 0.19 * p.x;
    float car = (p.x + 0.95 * t) * 0.92;
    float gap = smoothstep(0.03, 0.12, abs(fract(car) - 0.5));
    float panes = 1.0 - smoothstep(0.26, 0.46, abs(fract(4.0 * car) - 0.5));
    float row = 1.0 - smoothstep(0.053, 0.108, abs(y - 0.449));
    float window = smoothstep(0.18, 0.24, p.x) * (1.0 - smoothstep(0.87, 0.94, p.x));
    float wash = (0.18 + 0.82 * gap) * (0.28 + panes * (0.24 + 0.68 * row * window));
    float train = shutter(t, 2.2, 6.5, 8.5);
    vec3 lamps = vec3(1.0, 0.70, 0.36) * wash * train;
    vec3 glass = vec3(0.115, 0.21, 0.34) * light + lamps * (light + 0.26 * row * window * smoothstep(0.05, 0.27, light));
    return shutter(t, 1.3, 7.1, 9.0) * vec4(onGlass(glass, lamps * 0.13, frame), 0.52 + 0.35 * wash);
}

vec4 tremor(vec2 p, float light, float t, float frame) {
    float surge = pulse(t, 0.4, 2.0, 0.37) + 0.61 * pulse(t, 4.2, 0.82, 0.66);
    vec2 vent = (p - vec2(0.855, 0.38)) * vec2(5.2, 9.0);
    float glow = spot(vent / (0.65 + surge));
    float plume = spot(vent * vec2(2.8, 0.45)) * smoothstep(0.12, 0.82, light);
    float dust = motes(p * vec2(1.78, 1.0), t, max(t - 2.8, 0.0), 1.4);
    vec3 lava = mix(vec3(1.0, 0.16, 0.028), vec3(1.0, 0.67, 0.15), plume);
    float ash = dust * shutter(t - 2.8, 0.75, 2.4, 5.2);
    vec3 wash = lava * (0.20 + 0.57 * surge);
    vec3 glass = wash * (light + 0.32 * glow + 0.42 * ash) + vec3(0.35, 0.16, 0.06) * plume * surge;
    return shutter(t, 1.7, 6.1, 10.0) * vec4(onGlass(glass, wash * (0.035 + glow * 0.13), frame), 0.52 + 0.46 * surge);
}

vec4 searchlight(vec2 p, float light, float t, float frame) {
    // A follow spot slews in from the right, stalls, then overshoots.
    float aim = 1.24 - 0.81 * smoothstep(0.0, 3.6, t) - 0.72 * smoothstep(4.1, 7.9, t);
    aim += 0.038 * sin(2.9 * t);
    vec2 d = p - vec2(aim, 0.48 - aim * 0.19 + 0.043 * sin(t * 2.1));
    float beam = spot(vec2(4.3 * d.x, 3.8 * (d.y + 0.39 * d.x)));
    float haze = spot(vec2(2.7 * d.x, 1.8 * d.y));
    float blinds = 0.78 + 0.22 * sin(133.0 * (p.y + p.x * 0.19) - 4.0 * aim);
    float dust = motes(p * vec2(1.78, 1.0), t, 0.0, 1.4);
    vec3 lamp = vec3(0.85, 0.93, 1.0);
    vec3 glass = lamp * ((0.18 + 0.33 * haze + 0.79 * beam * blinds) * light
                      + beam * (0.065 + 0.35 * dust) * blinds);
    return shutter(t, 1.4, 6.3, 8.0) * vec4(onGlass(glass, lamp * (0.033 * haze + 0.19 * beam), frame), 0.46 + 0.50 * haze);
}

vec4 tram(vec2 p, float light, float t, float frame) {
    // One short car crosses the sun. Its pillars cast slanting shadows
    // through the shutters that lengthen towards the floor.
    float x = p.x + 0.28 * (p.y - 0.5);
    float car = (x - 0.5) * 0.57 - (t - 3.65) * 0.26;
    float body = 1.0 - smoothstep(0.44, 0.54, abs(car));
    float bars = smoothstep(0.27, 0.47, abs(fract(5.0 * car) - 0.5));
    float shadow = body * (0.25 + 0.73 * bars);
    vec3 sun = vec3(0.75, 0.54, 0.29) * (1.0 - shadow);
    vec3 daylight = vec3(0.09, 0.19, 0.33) + sun;
    vec3 glass = daylight * light + sun * 0.12 * smoothstep(0.61, 0.89, p.x);
    return shutter(t, 1.3, 5.85, 8.0) * vec4(onGlass(glass, sun * 0.17, frame), 0.54 + 0.52 * shadow);
}

vec4 reentry(vec2 p, float light, float t, float frame) {
    // A descending track clipped by the observation port. The plasma
    // trail stays on the path after the head disappears over the ridge.
    float x = 1.07 - 0.137 * t;
    float path = p.y - (0.13 + 0.43 * (0.97 - p.x));
    float along = p.x - x;
    float port = smoothstep(0.592, 0.63, p.x) * (1.0 - smoothstep(0.24, 0.34, p.y))
               * smoothstep(0.28, 0.53, light);
    float head = spot(vec2(along * 29.0, path * 44.0));
    float trail = smoothstep(-0.02, 0.0, along) * exp(-max(0.0, along) * 8.2 - abs(path) * 118.0);
    float streak = port * (head + trail);
    float blaze = pulse(t, 0.1, 2.25, 0.92);
    float landing = pulse(t, 3.55, 0.39, 0.71);
    float sky = spot((p - vec2(max(x, 0.67), 0.24)) * vec2(5.1, 6.7));
    vec3 wash = vec3(0.21, 0.12, 0.13) + vec3(0.52, 0.45, 0.31) * blaze
              + vec3(0.72, 0.24, 0.079) * landing;
    float dust = motes(p * vec2(1.78, 1.0), t, max(0.0, t - 6.3), 1.15);
    vec3 glass = wash * (light + 0.30 * sky + dust * 0.47 * smoothstep(6.3, 6.9, t))
               + vec3(1.0, 0.91, 0.72) * streak;
    return shutter(t, 0.92, 6.65, 10.0) * vec4(onGlass(glass, wash * (0.06 + sky * 0.15), frame),
                                               0.51 + 0.42 * (blaze + landing));
}

vec4 darkroom(vec2 p, float light, float t, float frame) {
    float flash = pulse(t, 1.32, 0.10, 3.25);
    float after = pulse(t, 1.39, 0.20, 0.91);
    float lamp = spot((p - vec2(0.94, 0.12)) * vec2(6.2, 4.0));
    float silver = smoothstep(0.41, 0.97, light);
    vec3 safe = vec3(0.59, 0.048, 0.018) * (1.0 - 0.78 * after);
    vec3 xenon = vec3(0.76, 0.87, 1.0) * flash + vec3(0.28, 0.15, 0.24) * after;
    vec3 glass = safe * (light + 0.16 * lamp) + xenon * (light + 0.31 * silver + 0.10 * p.x);
    return shutter(t, 0.94, 3.52, 6.0) * vec4(onGlass(glass, (safe + xenon) * 0.12, frame), 0.66 + 0.34 * flash);
}

vec4 aurora(vec2 p, float light, float t, float frame) {
    // Broad folds travel east and finer rays drift back through them.
    // The snow and instruments receive a much slower sky average.
    float phase = 9.0 * p.x - t * 1.35;
    float fold = sin(phase + 0.64 * sin(phase + t * 1.7));
    float base = 0.39 - 0.15 * p.x + 0.056 * fold;
    float altitude = base - p.y;
    float ray = 0.76 + 0.24 * sin(106.0 * p.x + 5.1 * t + fold * 6.4 + p.y * 8.0);
    float sky = shutter(p.x, 0.20, 0.93, 1.0) * shutter(p.y, 0.12, 0.39, 0.51);
    float curtain = sky * ray * exp(-7.2 * abs(altitude)) * (0.68 + 0.32 * fold);
    float swell = 0.75 + 0.25 * sin(1.62 * t - 1.0);
    vec3 colour = mix(vec3(0.11, 1.0, 0.62), vec3(0.54, 0.29, 1.0),
                      smoothstep(0.01, 0.17, altitude));
    vec3 wash = vec3(0.11, 0.27, 0.38) + vec3(0.02, 0.26, 0.12) * swell;
    vec3 glass = (wash + colour * curtain * 1.38) * light;
    return shutter(t, 2.5, 6.7, 10.0) * vec4(onGlass(glass, wash * 0.12 + colour * curtain * 0.08, frame),
                                               0.67 + 0.21 * swell);
}

// Four tiles with three monochrome exposures each. Clamp each ray to
// half a texel within the tile so a curved corner cannot see its neighbour.
vec3 roomMaps(vec2 p, float id) {
    float tile = floor((id - 1.0) / 3.0);
    vec2 offset = vec2(mod(tile, 2.0), floor(tile * 0.5));
    vec2 inset = 1.0 / vec2(textureSize(ReflectionRooms, 0));
    return texture(ReflectionRooms, (offset + clamp(p, inset, 1.0 - inset)) * 0.5).rgb;
}

vec4 reflection(vec2 uv, vec2 kick, float frameAlpha) {
    // Reflected rays turn twice as far as the glass normal.
    float aspect = params_push.OriginalSize.x / params_push.OriginalSize.y;
    vec2 scale = vec2(aspect * 0.5625, 1.0);
    scale /= max(scale.x, scale.y);
    vec2 room = 0.5 + (uv - 0.5 + 2.0 * bend(uv) + 2.0 * kick) * scale * 0.91;
    // A weak second return from the rear surface of the thick faceplate.
    float id = global.ReflectionRoom;
    vec3 maps = mix(roomMaps(room, id), roomMaps(room + (uv - 0.5) * 0.024, id), 0.14);
    float edge = 1.0 - smoothstep(0.34, 0.70, length(uv - 0.5));
    float t = global.ReflectionSeconds;
    if (id == 1.0) return vec4(mojave(room, maps.r, t, edge, frameAlpha), shutter(t, 0.14, 3.0, 10.0));
    if (id == 2.0) return vec4(patrol(room, maps.g, t, edge, frameAlpha), shutter(t, 1.25, 5.5, 7.0));
    if (id == 3.0) return vec4(breach(room, maps.b, t, edge, frameAlpha), shutter(t, 0.32, 8.86, 9.0));
    if (id == 4.0) return storm(room, maps.r, t, frameAlpha);
    if (id == 5.0) return express(room, maps.g, t, frameAlpha);
    if (id == 6.0) return tremor(room, maps.b, t, frameAlpha);
    if (id == 7.0) return searchlight(room, maps.r, t, frameAlpha);
    if (id == 8.0) return tram(room, maps.g, t, frameAlpha);
    if (id == 9.0) return reentry(room, maps.b, t, frameAlpha);
    if (id == 10.0) return darkroom(room, maps.r, t, frameAlpha);
    return aurora(room, maps.g, t, frameAlpha);
}
