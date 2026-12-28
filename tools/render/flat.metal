// SPDX-License-Identifier: AGPL-3.0-or-later
// The other two styles, from flat shapes: LOOK 1 is panes of glass, LOOK 2 lines. ICON says which, as in icons.metal.
// What comes out has the same parts as a carved icon, so any colours can be put on it later.
constant int A = 0, B = 1, D = 2, P = 3;
struct Part { float d; int role; float a; bool line; }; // how far, which colour, how dense the glass is, a mere line
inline float plus_(float2 t, float r) { return min(seg(t, float2(-r, 0), float2(r, 0)), seg(t, float2(0, -r), float2(0, r))); }
#if ICON == 1
// Arara's feather, from its logo.
constant float2 QUILL[16] = {float2(-0.606, -0.683), float2(-0.626, -0.665), float2(-0.638, -0.646), float2(-0.643, -0.626), float2(-0.641, -0.605), float2(-0.633, -0.583), float2(-0.619, -0.560), float2(-0.386, -0.233), float2(-0.276, -0.318), float2(-0.517, -0.649), float2(-0.532, -0.667), float2(-0.546, -0.681), float2(-0.560, -0.690), float2(-0.575, -0.693), float2(-0.590, -0.690), float2(-0.606, -0.683)};
constant float2 BACK[29] = {float2(-0.449, -0.403), float2(-0.494, -0.316), float2(-0.523, -0.228), float2(-0.537, -0.138), float2(-0.535, -0.048), float2(-0.519, 0.041), float2(-0.488, 0.127), float2(-0.297, 0.000), float2(-0.424, 0.246), float2(-0.392, 0.301), float2(-0.354, 0.353), float2(-0.312, 0.402), float2(-0.265, 0.447), float2(-0.215, 0.488), float2(-0.161, 0.526), float2(-0.008, 0.360), float2(-0.042, 0.589), float2(0.040, 0.622), float2(0.130, 0.649), float2(0.228, 0.670), float2(0.335, 0.686), float2(0.453, 0.697), float2(0.581, 0.704), float2(0.594, 0.702), float2(0.604, 0.697), float2(0.611, 0.690), float2(0.613, 0.681), float2(0.610, 0.669), float2(0.602, 0.657)};
constant float2 FRONT[30] = {float2(-0.449, -0.403), float2(0.602, 0.657), float2(0.615, 0.668), float2(0.626, 0.672), float2(0.637, 0.670), float2(0.644, 0.663), float2(0.649, 0.651), float2(0.649, 0.636), float2(0.633, 0.502), float2(0.610, 0.375), float2(0.580, 0.257), float2(0.543, 0.146), float2(0.498, 0.045), float2(0.445, -0.047), float2(0.216, 0.000), float2(0.365, -0.153), float2(0.327, -0.193), float2(0.287, -0.230), float2(0.244, -0.264), float2(0.199, -0.294), float2(0.152, -0.320), float2(0.102, -0.343), float2(-0.089, -0.271), float2(-0.013, -0.382), float2(-0.084, -0.400), float2(-0.156, -0.413), float2(-0.229, -0.421), float2(-0.303, -0.422), float2(-0.377, -0.416), float2(-0.449, -0.403)};
template <size_t N> float outline(float2 p, constant float2 (&v)[N]) {
    float d = 1e9; bool in = false;
    for (size_t i = 0, j = N - 1; i < N; j = i++) {
        d = min(d, seg(p, v[j], v[i])); if ((v[i].y > p.y) != (v[j].y > p.y) && p.x < (v[j].x - v[i].x) * (p.y - v[i].y) / (v[j].y - v[i].y) + v[i].x) in = !in;
    }
    return in ? -d : d;
}
#endif
Part part(int i, float2 q) {
    Part n = {1e9, A, 0., false};
#if ICON == 1 // terminal
    if (i == 0) n = {rb(q, float2(.32, -.62), float2(.29, .092), .06), B, .95, LOOK == 2};
    if (i == 1) n = {outline(q, QUILL), A, .80, LOOK == 2};
    if (i == 2) n = {outline(q, BACK) - .004, A, .62, false};
    if (i == 3) n = {outline(q, FRONT) - .004, A, .90, false};
#elif ICON == 2 // files
    if (i == 0) n = {smn(rb(q, float2(0, .10), float2(.66, .46), .15), rb(q, float2(-.34, .42), float2(.32, .20), .13), .06), B, .60, false};
    if (i == 1) n = {rb(q, float2(0, -.14), float2(.72, .44), .18), A, .80, false};
#elif ICON == 3 // calculator
    if (i < 4) { n = {rb(q, float2(i % 2 ? .345 : -.345, i / 2 ? -.345 : .345), float2(.300), .135), i == 3 ? B : A, i == 3 ? .96 : .62, false}; }
    else if (i < 8) {
        int j = i - 4; float2 t = q - float2(j % 2 ? .345 : -.345, j / 2 ? -.345 : .345); float r = .135, s;
        if (j == 0) s = plus_(t, r); else if (j == 1) s = seg(t, float2(-r, 0), float2(r, 0)); else if (j == 2) s = plus_(ro(t, 45.), r); else s = min(seg(t, float2(-r, .068), float2(r, .068)), seg(t, float2(-r, -.068), float2(r, -.068)));
        n = {s - .038, j == 3 ? P : D, 1., true};
    }
#elif ICON == 4 // notes
    if (i == 0) n = {rb(q, float2(-.07, .0), float2(.54, .67), .16), A, .74, false};
    if (i > 0 && i < 4) n = {seg(q, float2(-.38, .60 - .22 * i), float2(i == 3 ? -.10 : .24, .60 - .22 * i)) - .038, D, .85, true};
    if (i == 4) { float2 t = ro(q - float2(.31, -.26), 45.); n = {smn(rb(t, float2(.16, 0), float2(.38, .115), .05), tri(t, float2(-.20, .085), float2(-.20, -.085), float2(-.42, 0)) - .03, .02), B, .92, false}; }
#elif ICON == 5 // music
    if (i == 0) {
        q -= float2(.02, -.02); float2 u = ro(q - float2(-.34, -.43), 20.), v = ro(q - float2(.36, -.29), 20.);
        float h = min(length(u * float2(1., 1.28)) - .235, length(v * float2(1., 1.28)) - .235) * .8;
        float s = min(seg(q, float2(-.175, -.40), float2(-.175, .44)), seg(q, float2(.525, -.26), float2(.525, .575))) - .062, b = min(seg(q, float2(-.175, .38), float2(.525, .515)), seg(q, float2(-.175, .47), float2(.525, .605))) - .075;
        if (LOOK == 2) { b = seg(q, float2(-.175, .44), float2(.525, .575)) - .060; s = min(seg(q, float2(-.175, -.40), float2(-.175, .44)), seg(q, float2(.525, -.26), float2(.525, .575))) - .036; }
        n = {smn(smn(h, s, .06), b, .06), A, .88, false};
    }
#elif ICON == 6 // gallery
    float2 a = q - float2(-.30, .18), b = q - float2(.36, -.10); float e = sup(q, .80);
    if (i == 0) n = {length(q - float2(.34, .40)) - .18, P, .96, false};
    if (i == 1) n = {smx((a.y + sqrt(a.x * a.x + .016) * .90) * .75, sup(q, .80), .10), B, .66, false};
    if (i == 2) n = {smx((b.y + sqrt(b.x * b.x + .014) * .84) * .77, e, .10), A, .80, false};
#elif ICON == 7 // clock
    if (i == 0) n = {length(q) - .72, A, .70, false};
    if (i == 1) n = {seg(ro(q, 62.), float2(0), float2(0, .50)) - .050, D, .95, true};
    if (i == 2) n = {seg(ro(q, -52.), float2(0), float2(0, .34)) - .062, D, .95, true};
    if (i == 3) n = {length(q) - .095, B, 1., true};
#elif ICON == 8 // calendar
    float w = rb(q, float2(0, -.03), float2(.66, .64), .22);
    if (i == 0) n = {w, A, .72, false};
    if (i == 1) n = {smx(w, .24 - q.y, .02), B, .90, false};
    if (i > 1 && i < 8) { int x = (i - 2) % 3, y = (i - 2) / 3; n = {length(q - float2(-.34 + .34 * x, -.04 - .30 * y)) - .085, i == 6 ? B : D, .92, true}; }
    if (i > 7 && i < 10) n = {seg(q, float2(i == 8 ? -.32 : .32, .54), float2(i == 8 ? -.32 : .32, .72)) - (LOOK == 2 ? .036 : .055), A, 1., true};
#elif ICON == 10 // phone
    if (i == 0) n = {handset(q, .125, .195), A, .92, false};
#elif ICON == 11 // messages
    if (i == 0) n = {smn(rb(q, float2(.24, .28), float2(.46, .35), .26), tri(q, float2(.42, .04), float2(.62, .16), float2(.645, -.14)) - .04, .10), B, .58, false};
    if (i == 1) n = {smn(rb(q, float2(-.12, -.12), float2(.58, .42), .30), tri(q, float2(-.62, -.20), float2(-.26, -.44), float2(-.61, -.62)) - .05, .12), A, .82, false};
    if (i > 1 && i < 5) n = {length(q - float2(-.36 + .24 * (i - 2), -.12)) - .070, D, .90, true};
#elif ICON == 12 // flick
    if (i == 0) n = {rb(q, float2(0, .20), float2(.50, .42), .17), B, .52, false};
    if (i == 1) n = {rb(q, float2(0, -.07), float2(.70, .50), .22), A, .80, false};
    if (i == 2) n = {tri(q, float2(-.13, .12), float2(-.13, -.26), float2(.21, -.07)) - .065, D, .95, true};
#elif ICON == 15 // camera
    float r = length(q - float2(0, -.07));
    if (i == 0) n = {smn(rb(q, float2(0, -.06), float2(.72, .48), .20), rb(q, float2(0, .38), float2(.28, .17), .11), .08), A, .78, false};
    if (i == 1) n = {r - .30, B, .90, false};
    if (i == 2) n = {r - .13, D, .92, true};
    if (i == 3) n = {length(q - float2(.50, .22)) - .062, B, 1., true};
#elif ICON == 16 // recorder
    float2 u = q - float2(0, .06);
    if (i == 0) { float a = max(abs(length(u) - .44) - .050, u.y); a = min(a, min(seg(u, float2(-.44, 0), float2(-.44, .06)), seg(u, float2(.44, 0), float2(.44, .06))) - .050);
        n = {min(a, min(seg(q, float2(0, -.42), float2(0, -.62)), seg(q, float2(-.23, -.64), float2(.23, -.64))) - .050), B, .92, true}; }
    if (i == 1) n = {seg(q, float2(0, .07), float2(0, .47)) - .235, A, .86, false};
    if (i > 1 && i < 5) n = {seg(q, float2(-.075, .44 - .13 * (i - 2)), float2(.075, .44 - .13 * (i - 2))) - .028, D, .90, true};
#elif ICON == 17 // monitor
    if (i == 0) n = {rb(q, float2(0, .02), float2(.74, .58), .20), A, .74, false};
    if (i == 1) n = {min(min(seg(q, float2(-.50, -.04), float2(-.27, -.04)), seg(q, float2(-.27, -.04), float2(-.11, .32))), min(seg(q, float2(-.11, .32), float2(.11, -.29)), min(seg(q, float2(.11, -.29), float2(.25, .02)), seg(q, float2(.25, .02), float2(.50, .02))))) - .050, B, .96, true};
#elif ICON == 18 // weather
    if (i == 0) n = {length(q - float2(.27, .27)) - .32, P, .96, false};
    if (i == 1) n = {cloud(q - float2(-.06, -.14)), A, .80, false};
#elif ICON == 19 // contacts
    if (i < 3) n = {seg(q, float2(.60, .36 - .36 * i), float2(.68, .36 - .36 * i)) - .055, i == 0 ? P : B, .92, true};
    if (i == 3) n = {rb(q, float2(-.06, 0), float2(.58, .70), .20), A, .76, false};
    if (i == 4) n = {person(q - float2(-.06, .02)), D, .92, true};
#elif ICON == 20 // tasks
    if (i == 0) n = {length(q) - .70, A, .76, false};
    if (i == 1) n = {tick(q, 1.) - .078, B, .98, true};
#elif ICON == 21 // editor
    if (i == 0) n = {letter(q) - (LOOK == 2 ? .050 : .086), A, .92, LOOK == 2};
    if (i == 1) n = {seg(q, float2(.52, -.50), float2(.52, .54)) - .052, B, .98, true};
#elif ICON == 22 // converter
    if (i == 0) n = {arrow(q, float2(-.50, .28), float2(.50, .28), .26) - (LOOK == 2 ? .050 : .086), A, .92, LOOK == 2};
    if (i == 1) n = {arrow(q, float2(.50, -.28), float2(-.50, -.28), .26) - (LOOK == 2 ? .050 : .086), B, .92, LOOK == 2};
#elif ICON == 23 // mines
    if (i == 0) n = {burst(q, .42, .055), A, .80, false};
    if (i == 1) n = {length(q) - .15, B, .96, true};
#elif ICON == 24 // browser
    if (i == 0) n = {length(q) - .70, A, .76, false};
    if (i == 1) n = {globe(q, LOOK == 2 ? .64 : .60) - .030, B, .92, true};
#elif ICON == 25 // mail
    if (i == 0) n = {rb(q, float2(0), float2(.72, .52), .20), A, .78, false};
    if (i == 1) n = {smn(seg(q, float2(-.48, .24), float2(0, -.10)), seg(q, float2(.48, .24), float2(0, -.10)), .06) - .046, B, .96, true};
#elif ICON == 26 // video
    float2 t = ro(q - float2(-.66, .28), -9.);
    if (i == 0) n = {rb(q, float2(0, -.20), float2(.70, .43), .16), A, .78, false};
    if (i == 1) n = {rb(t, float2(.66, .12), float2(.68, .12), .07), B, .80, false};
    if (i == 2) n = {tri(q, float2(-.12, -.03), float2(-.12, -.37), float2(.18, -.20)) - .050, D, .95, true};
    if (i > 2 && i < 6) n = {seg(t, float2(.24 + .40 * (i - 3), .06), float2(.30 + .40 * (i - 3), .18)) - .032, D, .9, true};
#elif ICON == 27 || ICON == 28 // writer, sheet
    if (i == 0) n = {page(q), A, .76, false};
#if ICON == 27
    if (i == 1) n = {seg(q, float2(-.28, .36), float2(-.02, .36)) - .060, B, .96, true};
    if (i > 1 && i < 5) n = {seg(q, float2(-.28, .08 - .21 * (i - 2)), float2(i == 4 ? .04 : .28, .08 - .21 * (i - 2))) - .036, D, .88, true};
#else
    if (i == 1) n = {seg(q, float2(-.28, .32), float2(.06, .32)) - .070, B, .96, true};
    if (i > 1 && i < 8) n = {rb(q, float2(((i - 2) % 2) ? .17 : -.17, .04 - .23 * ((i - 2) / 2)), float2(.125, .070), .035), i == 7 ? B : D, .88, true};
#endif
#elif ICON == 29 // slides
    if (i == 0) n = {min(seg(q, float2(-.12, -.40), float2(-.26, -.66)), seg(q, float2(.12, -.40), float2(.26, -.66))) - .040, A, .92, true};
    if (i == 1) n = {rb(q, float2(0, .12), float2(.72, .48), .16), A, .76, false};
    if (i > 1 && i < 5) { float h = i == 2 ? .08 : i == 3 ? .22 : .38; n = {seg(q, float2(-.96 + .32 * i, -.14), float2(-.96 + .32 * i, -.14 + h)) - .072, i == 4 ? P : B, .94, true}; }
#elif ICON == 30 // store
    { float2 u = q - float2(0, .34), w = q - float2(0, -.04);
    if (i == 0) n = {max(abs(length(u) - .26) - .042, -u.y - .04), B, .92, true};
    if (i == 1) n = {rb(q, float2(0, -.16), float2(.60, .50), .20), A, .80, false};
    if (i == 2) n = {max(abs(length(w) - .25) - .040, w.y + .03), D, .92, true}; }
#elif ICON == 31 // games
    if (i == 0) n = {gamepad(q), A, .80, false};
    if (i == 1) n = {plus_(q - float2(-.32, .08), .12) - .042, D, .92, true};
    if (i == 2) n = {length(q - float2(.25, .01)) - .068, B, .98, true};
    if (i == 3) n = {length(q - float2(.42, .16)) - .068, P, .98, true};
#elif ICON == 32 // paint
    if (i == 0) n = {palette(q), A, .78, false};
    if (i > 0 && i < 5) { float a = rad(200. - 48. * (i - 1)); n = {length(q - float2(-.02, .02) - .40 * float2(cos(a), sin(a))) - .092, i == 2 ? B : i == 3 ? P : D, .94, true}; }
#elif ICON == 33 // code
    float2 t = float2(abs(q.x), q.y);
    if (i == 0) n = {min(seg(t, float2(.36, .32), float2(.64, 0)), seg(t, float2(.64, 0), float2(.36, -.32))) - (LOOK == 2 ? .050 : .080), A, .92, LOOK == 2};
    if (i == 1) n = {seg(q, float2(-.13, -.42), float2(.13, .42)) - (LOOK == 2 ? .050 : .072), B, .95, LOOK == 2};
#elif ICON == 34 // books
    if (i == 0) n = {leaf(q, -1.), A, .72, false};
    if (i == 1) n = {leaf(q, 1.), A, .86, false};
    if (i == 2) n = {max(rb(q, float2(.44, .20), float2(.075, .34), .02), -(q.y + .02 - abs(q.x - .44) * .8)), P, .96, true};
#elif ICON == 35 // key
    float2 t = ro(q - float2(-.20, .20), -45.);
    if (i == 0) { float k = smx(length(t) - .37, .14 - length(t), .02); k = min(k, max(min(rb(t, float2(.62, 0), float2(.40, .085), .05), min(rb(t, float2(.90, -.13), float2(.065, .17), .035), rb(t, float2(.68, -.11), float2(.065, .14), .035))), .30 - length(t))); n = {k, A, .88, false}; }
#elif ICON == 36 // maps
    if (i == 0) n = {rb(q, float2(0, -.24), float2(.70, .40), .14), B, .62, false};
    if (i == 1) n = {pin(q - float2(0, .08)), A, .86, false};
    if (i == 2) n = {length(q - float2(0, .32)) - .130, D, .92, true};
#elif ICON == 37 // download
    if (i == 0) n = {arrow(q, float2(0, .58), float2(0, -.14), .30) - (LOOK == 2 ? .050 : .086), A, .92, LOOK == 2};
    if (i == 1) n = {min(seg(q, float2(-.56, -.56), float2(.56, -.56)), min(seg(q, float2(-.56, -.56), float2(-.56, -.30)), seg(q, float2(.56, -.56), float2(.56, -.30)))) - (LOOK == 2 ? .050 : .076), B, .90, LOOK == 2};
#elif ICON == 14 // settings
    float r = length(q), k = rad(45.), a = atan2(q.y, q.x) + k * .5 + 6.2831853; a = fmod(a, k) - k * .5; float2 t = r * float2(cos(a), sin(a));
    if (i == 0) { float g = smn(r - .555, max(abs(t.y) - (.125 - .20 * (t.x - .62)), abs(t.x - .60) - .125) - .012, .10); n = {smx(g, .245 - r, .03), A, .84, false}; }
    if (i == 1) n = {r - .135, B, .96, false};
#endif
    return n;
}
struct Mix { float t; float4 w; float s; }; // how much of the tile is seen, of the four others, and of white light
Mix blend(Mix a, Mix b, float k) { return {mix(a.t, b.t, k), mix(a.w, b.w, k), mix(a.s, b.s, k)}; }
Mix look(float2 q, float px) {
    Mix sharp = {1., float4(0), 0.}, soft = sharp; float tile = sup(q, .965);
    float2 to = normalize(float2(-.45, .89));
#if LOOK == 1
    // The tile is a pane too: light from above, and a rim that catches it at two corners.
    float up = smoothstep(-1., 1., q.y); sharp.s = .10 * up * up; soft = sharp;
    { float2 e = float2(.004, 0), g = normalize(float2(sup(q + e.xy, .965) - tile, sup(q + e.yx, .965) - tile)); float c = dot(g, to);
      sharp.s += (.62 * pow(abs(c), 3.) + .08) * smoothstep(-.040, -.004, tile) + .10 * smoothstep(-.16, 0., tile) * max(c, 0.); }
#endif
    for (int i = 0; i < 10; i++) {
        Part n = part(i, q); if (n.d > 1e8) continue;
        float4 one = float4(n.role == A, n.role == B, n.role == D, n.role == P);
#if LOOK == 1
        float cover = clamp(.5 - n.d / px, 0., 1.), wide = 1. - smoothstep(-.13, .13, n.d);
        float down = part(i, q + float2(0, n.line ? .020 : .050)).d, reach = n.line ? .05 : .17;
        float dark = 1. - (n.line ? .16 : .30) * (1. - smoothstep(-reach * .4, reach, down)) * (1. - cover);
        sharp.t *= dark; sharp.w *= dark; sharp.s *= dark; soft.t *= dark; soft.w *= dark;
        // Through it one sees what is behind, blurred. It is denser at the top, and its rim shines.
        float a = n.a * (n.line ? 1. : mix(.80, 1.08, smoothstep(-.7, .7, q.y))); a = min(a, 1.);
        Mix pane = {soft.t * (1. - a), soft.w * (1. - a) + one * a, soft.s * (1. - a)};
        float2 e = float2(.004, 0), g = float2(part(i, q + e.xy).d - n.d, part(i, q + e.yx).d - n.d); g /= max(length(g), 1e-5);
        float c = dot(g, to), band = n.line ? .018 : .030;
        if (!n.line) pane.s += (.75 * pow(abs(c), 2.5) + .10) * smoothstep(-band, -.004, n.d) + .16 * smoothstep(-.13, 0., n.d) * max(c, 0.);
        sharp = blend(sharp, pane, cover); pane.s = 0; soft = blend(soft, pane, wide);
#else
        // What lies in front hides the lines behind it, with a little air around it.
        float width = .036, off = n.line ? n.d : abs(n.d + width) - width;
        if (!n.line) { float hide = clamp(.5 - (n.d - .055) / px, 0., 1.); sharp.w *= 1. - hide; sharp.t = mix(sharp.t, 1., hide); sharp.s *= 1. - hide; }
        float cover = clamp(.5 - off / px, 0., 1.), under = .35 * (1. - smoothstep(-.02, .035, off - .012)) * (1. - cover);
        sharp.t *= 1. - under; Mix ink = {0., one, .0}; if (n.role == D) ink.w = float4(1, 0, 0, 0); if (n.role == P) ink.w = ICON == 3 ? float4(0, 1, 0, 0) : one; sharp = blend(sharp, ink, cover);
#endif
    }
    return sharp;
}
kernel void trace(device float4* acc [[buffer(0)]], constant U& u [[buffer(1)]], uint2 g [[thread_position_in_grid]]) {
    g.y += uint(u.row); uint s = (g.x * 1973u + g.y * 9277u + u.frame * 26699u) | 1u; pcg(s); pcg(s);
    float2 j = float2(g) + float2(rn(s), rn(s)), q = (j / float2(u.w, u.h) - .5) * float2(2, -2) * u.zoom; Mix m = look(q, 2. * u.zoom / u.w);
    uint i = g.y * u.w + g.x, n = u.w * u.h; float all = m.t + m.w.x + m.w.y + m.w.z + m.w.w; float4 w = m.w / max(all, 1e-4);
    acc[i] += float4(float3(all), 1); acc[n + i] += float4(m.s, w.xyz); acc[2 * n + i] += float4(w.w, 0, 0, 0);
}
kernel void finish(device float4* acc [[buffer(0)]], constant U& u [[buffer(1)]], device ushort4* o [[buffer(2)]], uint2 g [[thread_position_in_grid]]) {}
