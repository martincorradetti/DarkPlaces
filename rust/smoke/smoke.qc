// Server program for the engine smoke test (see smoke.py).
// Compiled with fteqcc. Every line it prints must be identical whether the
// engine was built from the C files or from their Rust replacements.

entity self, other, world;
float time, frametime;
string mapname;
float trace_allsolid, trace_startsolid, trace_fraction;
vector trace_endpos, trace_plane_normal;
float trace_plane_dist;
entity trace_ent;
void end_sys_globals;

.float modelindex;
.vector absmin, absmax;
.float movetype, solid;
.vector origin, velocity, angles;
.string classname, model;
.vector mins, maxs, size;
.void() touch, think;
.float nextthink;
.entity groundentity, owner;
.float flags;
void end_sys_fields;

void(entity e, vector o) setorigin = #2;
void(entity e, vector lo, vector hi) setsize = #4;
entity() spawn = #14;
void(vector a, vector b, float nomonsters, entity ignore) traceline = #16;
string(float f) ftos = #26;
float(float f) floor = #37;
string(vector v) vtos = #27;
void(vector a, vector lo, vector hi, vector b, float nomonsters, entity ignore) tracebox = #90;
void(string s, ...) print = #339;
float(float ignorecase, string s, ...) crc16 = #494;
string(string digest, string s, ...) digest_hex = #639;
string(string format, ...) sprintf = #627;

float seed;
float frames;

// Deterministic pseudo random number in [0, 1); small enough to stay exact.
float() rnd =
{
	seed = seed * 421 + 1663;
	seed = seed - 7875 * floor(seed / 7875);
	return seed / 7875;
};

vector() rndpoint =
{
	vector v;
	v_x = rnd() * 1200 - 600;
	v_y = rnd() * 1200 - 600;
	v_z = rnd() * 600 - 300;
	return v;
};

void() hashes =
{
	print("SMOKE crc ", ftos(crc16(0, "123456789")), " ", ftos(crc16(0, "Hello World")), "\n");
	print("SMOKE crci ", ftos(crc16(1, "Hello World")), " ", ftos(crc16(1, "hello world")), "\n");
	print("SMOKE md4 ", digest_hex("MD4", "abc"), "\n");
	print("SMOKE md4 ", digest_hex("MD4", ""), "\n");
	print("SMOKE md4 ", digest_hex("MD4", "12345678901234567890123456789012345678901234567890123456789012345678901234567890"), "\n");
};

void() traces =
{
	float i;
	for (i = 0; i < 400; i = i + 1)
	{
		vector a, b;
		a = rndpoint();
		b = rndpoint();
		if (i < 200)
			traceline(a, b, 1, world);
		else
			tracebox(a, '-16 -16 -24', '16 16 32', b, 1, world);
		print("SMOKE trace ", sprintf("%d %d %.9g %.9v", trace_allsolid, trace_startsolid, trace_fraction, trace_endpos));
		print(sprintf(" %.9v %.9g\n", trace_plane_normal, trace_plane_dist));
	}
};

void() ball_touch =
{
	print("SMOKE touch ", sprintf("%.9v %.9v\n", self.origin, self.velocity));
};

void() ball_think =
{
	frames = frames + 1;
	print("SMOKE ball ", sprintf("%.9v %.9v\n", self.origin, self.velocity));
	self.nextthink = time + 0.1;
	if (frames == 40)
		print("SMOKE done\n");
};

void() worldspawn =
{
	entity ball;
	print("SMOKE map ", mapname, "\n");
	hashes();
	traces();
	ball = spawn();
	ball.classname = "ball";
	ball.movetype = 10; // MOVETYPE_BOUNCE
	ball.solid = 2; // SOLID_BBOX
	setsize(ball, '-8 -8 -8', '8 8 8');
	setorigin(ball, '10 20 100');
	ball.velocity = '310 170 50';
	ball.touch = ball_touch;
	ball.think = ball_think;
	ball.nextthink = time + 0.1;
};

void() StartFrame = {};
