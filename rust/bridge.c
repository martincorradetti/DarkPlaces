// What Rust replacements need from the structures of the client. Those are large and
// depend on how the engine is built, so describing them a second time in Rust would
// break sooner or later. Only linked if something in Rust uses it, see the makefile.

#include "quakedef.h"
#include "snd_main.h"
#ifdef USEXMP
#include "snd_xmp.h"
#endif

qbool Bridge_ViewUnderwater(void);
double Bridge_FrameTime(void);
qbool Bridge_CapturingVideo(void);
void Bridge_CaptureSound(const portable_sampleframe_t *frames, size_t length);
qbool Bridge_LoadModule(const char *filename, sfx_t *sfx);

#ifdef CONFIG_VIDEO_CAPTURE
// The video that is recorded. Described again in recording.rs.
typedef struct recording_s
{
	int width;
	int height;
	double framerate;
	int framestep;
	int soundrate;
	int soundchannels;
	int frame;
	int soundsampleframe;
	int screenwidth;
	int screenheight;
	const char *basename;
	unsigned char *outbuffer;
	const short (*rgbtoyuvscaletable)[3][256];
	const unsigned char (*yuvnormalizetable)[256];
	qbool *error;
	capturevideoformat_t *format;
	const char **formatextension;
	qfile_t **videofile;
	void (**writeendvideo)(void);
	void (**writevideoframe)(int num, u8 *in);
	void (**writesoundframe)(const portable_sampleframe_t *paintbuffer, size_t length);
	void **formatspecific;
}
recording_t;

recording_t Bridge_Recording(void);
#endif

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

// Loads a music module, unless the sound is already loaded. Returns whether it is. Never,
// if the engine is built without support for modules.
qbool Bridge_LoadModule(const char *filename, sfx_t *sfx)
{
#ifdef USEXMP
	return XMP_LoadModFile(filename, sfx);
#else
	return false;
#endif
}

#ifdef CONFIG_VIDEO_CAPTURE
recording_t Bridge_Recording(void)
{
	capturevideostate_t *video = &cls.capturevideo;
	recording_t recording =
	{
		video->width, video->height, video->framerate, video->framestep, video->soundrate, video->soundchannels, video->frame,
		video->soundsampleframe, vid.mode.width, vid.mode.height, video->basename, video->outbuffer,
		(const short (*)[3][256])video->rgbtoyuvscaletable, (const unsigned char (*)[256])video->yuvnormalizetable,
		&video->error, &video->format, &video->formatextension, &video->videofile, &video->writeEndVideo,
		&video->writeVideoFrame, &video->writeSoundFrame, &video->formatspecific,
	};

	return recording;
}
#endif
