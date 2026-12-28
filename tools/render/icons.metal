// SPDX-License-Identifier: AGPL-3.0-or-later
// The carved icons. ICON says which; each stands on a tile from -1 to 1 whose face is at 0.
// Materials: 40 the tile, 41 what matters, 45 the second colour, 42 dark, 46 paper.
#define PUT(D, Z, H, R, M) { float c_ = extr((D), p.z - (Z), (H), (R)); if (c_ < d) { d = c_; m = (M); } }
constant int A = 41, B = 45, D = 42, P = 46;
float solid(float3 p, thread int& m) {
    float2 q = p.xy; float d = extr(sup(q, .975), p.z + .12, .12, .05); m = 40;
#if ICON == 2 // files
    float b = smn(rb(q, float2(0, .06), float2(.68, .46), .13), rb(q, float2(-.36, .40), float2(.32, .19), .11), .05);
    PUT(b, .05, .045, .02, B)
    PUT(rb(ro(q - float2(.03, .10), 2.), float2(0), float2(.56, .34), .06), .118, .012, .008, P)
    float2 f = q - float2(0, -.17); float wide = .68 + .02 * f.y;
    PUT(rb(f, float2(0), float2(wide, .40), .14), .20, .055, .03, A)
    PUT(rb(q, float2(0, -.38), float2(.17, .030), .029), .258, .012, .006, B)
#elif ICON == 3 // calculator
    for (int i = 0; i < 4; i++) {
        float2 c = float2(i % 2 ? .345 : -.345, i / 2 ? -.345 : .345), t = q - c; float s;
        PUT(rb(t, float2(0), float2(.295), .115), .07, .06, .032, i == 3 ? B : A)
        if (i == 0) s = min(seg(t, float2(-.135, 0), float2(.135, 0)), seg(t, float2(0, -.135), float2(0, .135)));
        else if (i == 1) s = seg(t, float2(-.135, 0), float2(.135, 0));
        else if (i == 2) s = min(seg(t, float2(-.10, -.10), float2(.10, .10)), seg(t, float2(-.10, .10), float2(.10, -.10)));
        else s = min(seg(t, float2(-.13, .068), float2(.13, .068)), seg(t, float2(-.13, -.068), float2(.13, -.068)));
        PUT(s - .036, .137, .016, .010, i == 3 ? P : D)
    }
#elif ICON == 4 // notes
    PUT(rb(q, float2(-.06, .0), float2(.53, .67), .12), .06, .045, .02, A)
    for (int i = 0; i < 4; i++) PUT(rb(q, float2(-.06 - (i == 3 ? .15 : i == 2 ? .06 : 0.), .40 - .19 * i), float2(i == 3 ? .18 : i == 2 ? .27 : .33, .034), .033), .108, .012, .008, D)
    float2 t = ro(q - float2(.31, -.24), 45.);
    PUT(rb(t, float2(.12, 0), float2(.36, .105), .03), .23, .085, .04, B)
    PUT(rb(t, float2(.50, 0), float2(.055, .105), .03), .23, .087, .04, P)
    float tip = tri(t, float2(-.235, .092), float2(-.235, -.092), float2(-.475, 0)) - .012;
    PUT(tip, .23, .062, .03, P) PUT(max(tip, t.x + .405), .23, .067, .02, D)
#elif ICON == 5 // music
    q -= float2(.02, -.02);
    float2 u = ro(q - float2(-.33, -.43), 20.), v = ro(q - float2(.35, -.30), 20.);
    float n = min(length(u * float2(1., 1.28)) - .215, length(v * float2(1., 1.28)) - .215) * .8;
    float st = min(seg(q, float2(-.175, -.40), float2(-.175, .36)), seg(q, float2(.505, -.27), float2(.505, .49))) - .052;
    float bm = min(seg(q, float2(-.175, .36), float2(.505, .49)), seg(q, float2(-.175, .47), float2(.505, .60))) - .066; bm = smn(bm, seg(q, float2(-.175, .415), float2(.505, .545)) - .07, .04);
    PUT(n, .11, .09, .06, A) PUT(st, .10, .055, .035, A) PUT(bm, .13, .075, .035, B)
#elif ICON == 6 // gallery
    float edge = sup(q, .945); float2 a = q - float2(-.32, .16), b = q - float2(.38, -.10);
    float fa = (a.y + sqrt(a.x * a.x + .012) * .86) * .76, fb = (b.y + sqrt(b.x * b.x + .010) * .80) * .78;
    PUT(length(q - float2(.36, .42)) - .19, .05, .055, .045, P)
    PUT(max(fa, edge), .045, .04, .018, B) PUT(max(fb, edge), .125, .05, .022, A)
#elif ICON == 7 // clock
    float r = length(q); PUT(r - .735, .05, .05, .035, A)
    for (int i = 0; i < 12; i++) { float2 t = ro(q, 30. * i); bool big = i % 3 == 0; PUT(rb(t, float2(0, big ? .555 : .585), float2(big ? .030 : .016, big ? .072 : .042), big ? .028 : .015), .102, .008, .005, D) }
    float2 hh = ro(q, -52.), mm = ro(q, 62.);
    PUT(seg(hh, float2(0, -.09), float2(0, .33)) - .052, .165, .024, .018, D) PUT(seg(mm, float2(0, -.11), float2(0, .50)) - .040, .222, .020, .015, D)
    PUT(r - .085, .245, .035, .025, B)
#elif ICON == 8 // calendar
    float2 c = float2(0, -.03); float w = rb(q, c, float2(.64, .62), .17);
    PUT(w, .06, .05, .028, A) PUT(max(w, .27 - q.y), .085, .046, .024, B)
    for (int i = 0; i < 2; i++) PUT(seg(q, float2(i ? .31 : -.31, .52), float2(i ? .31 : -.31, .68)) - .052, .16, .045, .03, D)
    for (int i = 0; i < 12; i++) { int x = i % 4, y = i / 4; if (i == 11) continue; PUT(rb(q, float2(-.405 + .27 * x, .09 - .235 * y), float2(.082), .034), .116, .016, .012, i == 6 ? B : D) }
#elif ICON == 10 // phone
    PUT(handset(q, .115, .185), .13, .10, .06, A)
#elif ICON == 11 // messages
    float b = smn(rb(q, float2(.22, .27), float2(.47, .34), .24), tri(q, float2(.40, .04), float2(.62, .16), float2(.645, -.13)) - .035, .10);
    PUT(b, .05, .045, .025, B)
    float f = smn(rb(q, float2(-.12, -.11), float2(.56, .40), .28), tri(q, float2(-.60, -.20), float2(-.26, -.42), float2(-.60, -.60)) - .045, .12);
    PUT(f, .18, .055, .032, A) for (int i = 0; i < 3; i++) PUT(length(q - float2(-.35 + .23 * i, -.11)) - .062, .238, .014, .010, D)
#elif ICON == 12 // flick
    PUT(rb(q, float2(0, .19), float2(.50, .44), .15), .045, .04, .02, B) PUT(rb(q, float2(0, -.06), float2(.68, .50), .19), .155, .055, .032, A)
    float t = tri(q, float2(-.125, .125), float2(-.125, -.245), float2(.205, -.06)) - .055; PUT(t, .222, .024, .016, D)
#elif ICON == 15 // camera
    float b = smn(rb(q, float2(0, -.06), float2(.70, .46), .17), rb(q, float2(0, .38), float2(.27, .15), .09), .08);
    PUT(b, .06, .055, .03, A)
    float r = length(q - float2(0, -.07));
    PUT(r - .335, .15, .055, .028, B) PUT(r - .255, .185, .040, .020, D) PUT(length(q - float2(-.085, .02)) - .062, .232, .010, .008, P)
    PUT(length(q - float2(.50, .23)) - .058, .125, .016, .012, B)
#elif ICON == 16 // recorder
    float2 t = q - float2(0, .20);
    PUT(seg(t, float2(0, -.13), float2(0, .27)) - .225, .15, .12, .09, A)
    float2 u = q - float2(0, .06); float arc = max(abs(length(u) - .43) - .048, u.y);
    arc = min(arc, min(seg(u, float2(-.43, 0), float2(-.43, .06)), seg(u, float2(.43, 0), float2(.43, .06))) - .048);
    PUT(arc, .08, .045, .03, B) PUT(seg(q, float2(0, -.40), float2(0, -.60)) - .048, .08, .045, .03, B) PUT(seg(q, float2(-.23, -.63), float2(.23, -.63)) - .052, .08, .045, .03, B)
    for (int i = 0; i < 3; i++) PUT(rb(t, float2(0, .24 - .13 * i), float2(.105, .024), .023), .268, .010, .006, D)
#elif ICON == 17 // monitor
    PUT(rb(q, float2(0, .02), float2(.72, .56), .17), .06, .05, .028, A)
    float w = min(min(seg(q, float2(-.52, -.04), float2(-.27, -.04)), seg(q, float2(-.27, -.04), float2(-.11, .32))), min(seg(q, float2(-.11, .32), float2(.11, -.29)), min(seg(q, float2(.11, -.29), float2(.25, .02)), seg(q, float2(.25, .02), float2(.52, .02)))));
    PUT(w - .050, .125, .030, .020, B)
#elif ICON == 14 // settings
    float r = length(q), k = rad(36.), a = atan2(q.y, q.x) + k * .5 + 6.2831853; a = fmod(a, k) - k * .5; float2 t = r * float2(cos(a), sin(a));
    float tooth = max(abs(t.y) - (.098 - .20 * (t.x - .62)), abs(t.x - .60) - .125) * .95 - .012;
    q /= .95; r /= .95; float g = smn(r - .575, tooth / .95, .05); g = max(g, .385 - r);
    PUT(g * .95, .11, .085, .035, A) PUT(max(r - .335, .215 - r), .09, .055, .022, B) PUT(r - .125, .11, .07, .035, A)
    for (int i = 0; i < 3; i++) { float2 s = ro(q, 120. * i); PUT(rb(s, float2(0, .27), float2(.045, .14), .02), .06, .05, .018, A) }
#endif
    return d;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.f0 = .05; M.rough = .38; M.alb = .42;
    if (m == 40) M.rough = .42;
    if (m == 41 || m == 45) { M.f0 = .07; M.rough = .30; }
    if (m == 42) { M.alb = .06; M.rough = .24; M.f0 = .06; }
#ifdef CT
    M.alb = m == 40 ? float3(CT) * (1. + .16 * p.y) : m == 41 ? float3(CA) : m == 45 ? float3(CB) : m == 42 ? float3(CD) : float3(CP);
#endif
    return M;
}
constant float3 LC = float3(-4.0, 2.7, 3.0), LU = float3(.35, 1.25, 0), LV = float3(.55, 0, .85), LE = float3(1) * 5.0;
float3 env(float3 d) {
    float s = smoothstep(.30, .98, dot(d, normalize(float3(-.70, .55, .45)))), b = smoothstep(.70, .98, dot(d, normalize(float3(.62, .62, .48))));
    return float3(.085 + .06 * d.y + .85 * s + .14 * b);
}
