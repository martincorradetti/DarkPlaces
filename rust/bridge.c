// What Rust replacements need from the structures of the client. Those are large and
// depend on how the engine is built, so describing them a second time in Rust would
// break sooner or later. Only linked if something in Rust uses it, see the makefile.

#include "quakedef.h"
#include "snd_main.h"

qbool Bridge_ViewUnderwater(void);
double Bridge_FrameTime(void);
qbool Bridge_CapturingVideo(void);
void Bridge_CaptureSound(const portable_sampleframe_t *frames, size_t length);

// Whether the player's eyes are under water.
qbool Bridge_ViewUnderwater(void)
{
	return cl.view_underwater;
}

// The length of this frame in seconds, whatever the speed of the game is.
double Bridge_FrameTime(void)
{
	return cl.realframetime;
}

qbool Bridge_CapturingVideo(void)
{
#ifdef CONFIG_VIDEO_CAPTURE
	return cls.capturevideo.active;
#else
	return false;
#endif
}

// Adds sound to the video. Only while capturing one.
void Bridge_CaptureSound(const portable_sampleframe_t *frames, size_t length)
{
#ifdef CONFIG_VIDEO_CAPTURE
	SCR_CaptureVideo_SoundFrame(frames, length);
#endif
}
