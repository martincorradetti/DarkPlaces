// What the part of fs.c about open files needs from the rest, see build.rs. The files are real ones.

// zlib is always there, but these say whether the engine has loaded it.
int inflate(z_stream *strm, int flush);
int inflateEnd(z_stream *strm);
int inflateInit2_(z_stream *strm, int windowBits, const char *version, int stream_size);
int inflateReset(z_stream *strm);
int deflateInit2_(z_stream *strm, int level, int method, int windowBits, int memLevel, int strategy, const char *version, int stream_size);
int deflateEnd(z_stream *strm);
int deflate(z_stream *strm, int flush);
#define qz_inflate inflate
#define qz_inflateEnd inflateEnd
#define qz_inflateReset inflateReset
#define qz_deflateEnd deflateEnd
#define qz_deflate deflate
#define qz_inflateInit2(strm, windowBits) \
	inflateInit2_((strm), (windowBits), ZLIB_VERSION, sizeof(z_stream))
#define qz_deflateInit2(strm, level, method, windowBits, memLevel, strategy) \
	deflateInit2_((strm), (level), (method), (windowBits), (memLevel), (strategy), ZLIB_VERSION, sizeof(z_stream))
static qbool zlib_dll = true;

// The header declares them with their usual names.
qfile_t *FS_SysOpen(const char *filepath, const char *mode, qbool nonblocking);
qfile_t *FS_OpenPackedFile(pack_t *pack, int pack_ind);
int FS_Close(qfile_t *file);
void FS_Purge(qfile_t *file);
int FS_Seek(qfile_t *file, fs_offset_t offset, int whence);
fs_offset_t FS_Read(qfile_t *file, void *buffer, size_t buffersize);
fs_offset_t FS_Write(qfile_t *file, const void *data, size_t datasize);

mempool_t *fs_mempool;
cvar_t developer_loadfile;

// The files that the game finds and writes, whatever their names.
static char virtual_path[MAX_OSPATH], real_path[MAX_OSPATH];
static qfile_t *(*open_in_rust)(const char *filepath, const char *mode, qbool nonblocking);

void oracle_prepare_files(qbool zlib, int messages, const char *found, const char *written, qfile_t *(*open)(const char *, const char *, qbool))
{
	extern mempool_t *snd_mempool;

	fs_mempool = snd_mempool;
	tempmempool = zonemempool;
	zlib_dll = zlib;
	developer_loadfile.integer = messages;
	dp_strlcpy(virtual_path, found, sizeof(virtual_path));
	dp_strlcpy(real_path, written, sizeof(real_path));
	open_in_rust = open;
}

qfile_t *oracle_open_virtual_file(const char *filepath, qbool quiet)
{
	Con_Printf("open %s %i\n", filepath, quiet);
	return *virtual_path ? open_in_rust(virtual_path, "rb", false) : NULL;
}

qfile_t *oracle_open_real_file(const char *filepath, const char *mode, qbool quiet)
{
	Con_Printf("open %s %s %i\n", filepath, mode, quiet);
	return *real_path ? open_in_rust(real_path, mode, false) : NULL;
}

static qfile_t *open_virtual(const char *filepath, qbool quiet)
{
	Con_Printf("open %s %i\n", filepath, quiet);
	return *virtual_path ? FS_SysOpen(virtual_path, "rb", false) : NULL;
}

static qfile_t *open_real(const char *filepath, const char *mode, qbool quiet)
{
	Con_Printf("open %s %s %i\n", filepath, mode, quiet);
	return *real_path ? FS_SysOpen(real_path, mode, false) : NULL;
}

#define FS_OpenVirtualFile open_virtual
#define FS_OpenRealFile open_real

// The part in Rust uses these, too. They are the same as in fs.c.
filedesc_t FS_DuplicateHandle(const char *path, filedesc_t handle)
{
	return FILEDESC_DUP(path, handle);
}

qbool FS_ZlibLoaded(void)
{
	return zlib_dll;
}

// How many streams of zlib the part in Rust has started and not ended.
static int zlib_streams;

int oracle_zlib_streams(void)
{
	return zlib_streams;
}

int FS_InflateInit(z_stream *strm)
{
	int result = qz_inflateInit2(strm, -MAX_WBITS);

	zlib_streams += result == Z_OK;
	return result;
}

int FS_InflateMore(z_stream *strm, int flush)
{
	return qz_inflate(strm, flush);
}

int FS_InflateReset(z_stream *strm)
{
	return qz_inflateReset(strm);
}

int FS_InflateEnd(z_stream *strm)
{
	int result = qz_inflateEnd(strm);

	zlib_streams -= result == Z_OK;
	return result;
}

int FS_DeflateInit(z_stream *strm, int level)
{
	int result = qz_deflateInit2(strm, level, Z_DEFLATED, -MAX_WBITS, Z_MEMLEVEL_DEFAULT, Z_BINARY);

	zlib_streams += result == Z_OK;
	return result;
}

int FS_DeflateMore(z_stream *strm, int flush)
{
	return qz_deflate(strm, flush);
}

int FS_DeflateEnd(z_stream *strm)
{
	int result = qz_deflateEnd(strm);

	// Data that isn't finished is also freed.
	zlib_streams -= result == Z_OK || result == Z_DATA_ERROR;
	return result;
}

int FS_SysOpenFD(const char *filepath, const char *mode, qbool nonblocking)
{
	int flags = mode[0] == 'r' ? 0 : O_CREAT | (mode[0] == 'w' ? O_TRUNC : O_APPEND);

	if (nonblocking)
		Con_Printf("nonblocking\n");
	return open(filepath, flags | O_BINARY | (strchr(mode, '+') ? O_RDWR : mode[0] == 'r' ? O_RDONLY : O_WRONLY), 0666);
}

#define FS_SysOpenFiledesc FS_SysOpenFD

void oracle_file_layout(size_t *layout)
{
	layout[0] = sizeof(packfile_t);
	layout[1] = offsetof(packfile_t, offset);
	layout[2] = offsetof(packfile_t, realsize);
	layout[3] = sizeof(pack_t);
	layout[4] = offsetof(pack_t, handle);
	layout[5] = offsetof(pack_t, files);
	layout[6] = sizeof(z_stream);
	layout[7] = offsetof(z_stream, total_out);
}

// An archive with one file, for both versions.
pack_t *oracle_open_archive(const char *path, const char *name, fs_offset_t offset, fs_offset_t packsize, fs_offset_t realsize, int flags)
{
	pack_t *pack = (pack_t *)calloc(1, sizeof(*pack));

	dp_strlcpy(pack->filename, path, sizeof(pack->filename));
	pack->handle = FS_SysOpenFD(path, "rb", false);
	pack->files = (packfile_t *)calloc(1, sizeof(*pack->files));
	pack->numfiles = 1;
	dp_strlcpy(pack->files->name, name, sizeof(pack->files->name));
	pack->files->offset = offset;
	pack->files->packsize = packsize;
	pack->files->realsize = realsize;
	pack->files->flags = flags;
	return pack;
}

void oracle_close_archive(pack_t *pack)
{
	if (pack->handle != -1)
		close(pack->handle);
	free(pack->files);
	free(pack);
}
