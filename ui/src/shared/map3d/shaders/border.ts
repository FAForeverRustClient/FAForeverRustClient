// The frame around the map, ported from `MapImager` in FAForever/fa's
// `effects/mesh.fx`. Its two passes, the colour and then the glow in the alpha
// channel, are one here.

export const BORDER_VERTEX = /* glsl */ `
uniform mat4 View;
uniform mat4 Projection;
uniform vec3 Middle;
uniform float Scale;
uniform vec2 Turn;                    // cosine and sine
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in vec3 tangent;
layout(location = 3) in vec3 binormal;
layout(location = 4) in vec2 uv0;
layout(location = 5) in vec2 uv1;
out vec3 vNormal;
out vec3 vTangent;
out vec3 vBinormal;
out vec4 vTexcoord0;
vec3 turned(vec3 v) { return vec3(Turn.x * v.x + Turn.y * v.z, v.y, Turn.x * v.z - Turn.y * v.x); }
void main() {
  vNormal = turned(normal);
  vTangent = turned(tangent);
  vBinormal = turned(binormal);
  vTexcoord0 = vec4(uv0, uv1);
  gl_Position = Projection * (View * vec4(Middle + Scale * turned(position), 1.0));
}
`;

export const BORDER_FRAGMENT = /* glsl */ `
uniform sampler2D albedoSampler;
uniform sampler2D normalsSampler;
uniform sampler2D specularSampler;
uniform vec3 sunDirection;
in vec3 vNormal;
in vec3 vTangent;
in vec3 vBinormal;
in vec4 vTexcoord0;
out vec4 outColor;
void main() {
  const float glowMinimum = 0.010;
  vec3 n = 2.0 * texture(normalsSampler, vTexcoord0.zw).gaa - 1.0;
  n.z = sqrt(max(1.0 - n.x * n.x - n.y * n.y, 0.0));
  vec3 normal = normalize(n.x * vBinormal + n.y * vTangent + n.z * vNormal);
  vec4 albedo = texture(albedoSampler, vTexcoord0.xy);
  float mask = texture(specularSampler, vTexcoord0.xy).b;
  float shade = mix(clamp(dot(sunDirection, normal), 0.0, 1.0), 1.0, mask);
  outColor = vec4(shade * (albedo.rgb + albedo.aaa) + 0.02, mask + glowMinimum);
}
`;
