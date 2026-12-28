#version 300 es
precision mediump float;

uniform float u_time;
uniform vec2 u_resolution;
uniform float u_pixelRatio;
uniform vec3 u_colorA;
uniform vec3 u_colorB;
uniform vec3 u_colorC;
uniform vec3 u_colorBack;
uniform float u_speed;

out vec4 fragColor;

void main() {
  vec2 uv = (gl_FragCoord.xy / (u_resolution * u_pixelRatio)) * 2.0 - 1.0;
  uv.x *= u_resolution.x / max(u_resolution.y, 1.0);
  float t = u_time * u_speed;
  float ang = atan(uv.y, uv.x);
  float rad = length(uv);
  // Integer windings so sin() stays continuous across atan's -PI/PI seam.
  float bands = 0.5 + 0.5 * sin(ang * 8.0 + rad * 9.5 - t * 2.2);
  float bands2 = 0.5 + 0.5 * sin(ang * 5.0 - rad * 12.0 - t * 1.4);
  vec3 col = mix(u_colorBack * 0.35, u_colorA, bands * 0.7);
  col = mix(col, u_colorB, bands2 * 0.45);
  col = mix(col, u_colorC, smoothstep(0.72, 0.98, bands) * 0.28);
  float hole = smoothstep(0.0, 0.42, rad);
  float edge = 1.0 - smoothstep(1.15, 1.7, rad);
  col = mix(u_colorBack * 0.5, col, hole * edge);
  fragColor = vec4(col, 1.0);
}
