// snd_mem.c once more, as in a build without support for music modules (DP_LINK_XMP).

#undef USEXMP

#undef Snd_CreateRingBuffer
#define Snd_CreateRingBuffer plain_Snd_CreateRingBuffer
#undef S_LoadSound
#define S_LoadSound plain_S_LoadSound

#include "../../../snd_mem.c"
