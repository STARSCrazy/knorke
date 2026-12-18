// Clears one light's row of the cube atlas (3D-3 C3) to "nothing" (the CPU's infinite depth; f32::MAX as the sun
// map's clear): the pass keeps the other rows, whose lights did not change. Drawn with scene3d_backdrop.vert.
float main() : SV_Target0
{
    return 3.4028235e38;
}
