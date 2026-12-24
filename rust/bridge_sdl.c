// Opening an audio device for snd_sdl.rs, so that it doesn't have to describe the structures
// of SDL, and starting threads for thread_sdl.rs. See bridge.c.

#include <SDL.h>

#include "darkplaces.h"

// SDL_AudioSpec without what the engine doesn't use. Described again in snd_sdl.rs.
typedef struct audiospec_s
{
	int freq, format, channels, samples;
}
audiospec_t;

int Bridge_InitAudio(void);
int Bridge_AudioFormat(int width);
int Bridge_OpenAudioDevice(const audiospec_t *wanted, SDL_AudioCallback callback, audiospec_t *obtained);
void *Bridge_CreateThread(SDL_ThreadFunction work, const char *name, void *data);

// Returns 0 if it worked.
int Bridge_InitAudio(void)
{
	return SDL_InitSubSystem(SDL_INIT_AUDIO);
}

// The format for samples of 1, 2 or 4 bytes.
int Bridge_AudioFormat(int width)
{
	return width == 1 ? AUDIO_U8 : (width == 2 ? AUDIO_S16SYS : AUDIO_F32);
}

// Opens the default device, which waits then. The callback gets sound for it in a thread of
// its own, while that has the lock of the device. Returns 0 if there is none.
int Bridge_OpenAudioDevice(const audiospec_t *wanted, SDL_AudioCallback callback, audiospec_t *obtained)
{
	SDL_AudioSpec wantspec, obtainspec;
	int device;

	memset(&wantspec, 0, sizeof(wantspec));
	wantspec.callback = callback;
	wantspec.freq = wanted->freq;
	wantspec.format = wanted->format;
	wantspec.channels = wanted->channels;
	wantspec.samples = wanted->samples;
	device = SDL_OpenAudioDevice(NULL, 0, &wantspec, &obtainspec, SDL_AUDIO_ALLOW_FREQUENCY_CHANGE | SDL_AUDIO_ALLOW_CHANNELS_CHANGE);
	if (device)
	{
		obtained->freq = obtainspec.freq;
		obtained->format = obtainspec.format;
		obtained->channels = obtainspec.channels;
		obtained->samples = obtainspec.samples;
	}
	return device;
}

// This is a macro on Windows, which adds functions of the C library. Returns NULL if it
// didn't work.
void *Bridge_CreateThread(SDL_ThreadFunction work, const char *name, void *data)
{
	return SDL_CreateThread(work, name, data);
}
