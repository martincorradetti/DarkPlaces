// Server program for the generated map of the demo tests (see difftest.py).
// Compiled with fteqcc. It keeps every kind of movement and collision query
// that the engine offers busy: walking, stepping monsters, lifts, rotating
// doors, bouncing and flying things, water, triggers and all types of trace.

entity self, other, world;
float time, frametime;
string mapname;
vector v_forward, v_up, v_right;
float trace_allsolid, trace_startsolid, trace_fraction;
vector trace_endpos, trace_plane_normal;
float trace_plane_dist;
entity trace_ent;
void end_sys_globals;

.float modelindex;
.vector absmin, absmax;
.float ltime;
.float movetype, solid;
.vector origin, oldorigin, velocity, angles, avelocity;
.string classname, model;
.float frame, skin, effects;
.vector mins, maxs, size;
.void() touch, use, think, blocked;
.float nextthink;
.entity groundentity;
.float health;
.float takedamage;
.float button0, button1, button2, impulse;
.float fixangle;
.vector v_angle, view_ofs;
.entity enemy, goalentity, owner, chain;
.float flags;
.float ideal_yaw, yaw_speed;
.float teleport_time;
.vector movedir;
void end_sys_fields;

.float bounce_factor;	// read by the engine as an extension
.float attack_finished, count;

float MOVETYPE_NONE = 0, MOVETYPE_WALK = 3, MOVETYPE_STEP = 4, MOVETYPE_TOSS = 6, MOVETYPE_PUSH = 7;
float MOVETYPE_FLYMISSILE = 9, MOVETYPE_BOUNCE = 10, MOVETYPE_BOUNCEMISSILE = 11;
float SOLID_NOT = 0, SOLID_TRIGGER = 1, SOLID_BBOX = 2, SOLID_SLIDEBOX = 3, SOLID_BSP = 4;
float FL_CLIENT = 8, FL_MONSTER = 32, FL_ONGROUND = 512;
float MSG_BROADCAST = 0, SVC_TEMPENTITY = 23, TE_EXPLOSION = 3, TE_GUNSHOT = 2;

void(vector ang) makevectors = #1;
void(entity e, vector o) setorigin = #2;
void(entity e, string m) setmodel = #3;
void(entity e, vector lo, vector hi) setsize = #4;
float() random = #7;
vector(vector v) normalize = #9;
float(vector v) vlen = #12;
entity() spawn = #14;
void(entity e) remove = #15;
void(vector a, vector b, float movetype_, entity ignore) traceline = #16;
entity() checkclient = #17;
entity(vector org, float rad) findradius = #22;
float(float yaw, float dist) walkmove = #32;
float() droptofloor = #34;
float(float f) floor = #37;
float(entity e) checkbottom = #40;
float(vector v) pointcontents = #41;
vector(entity e, float speed) aim = #44;
void() ChangeYaw = #49;
void(float to, float f) WriteByte = #52;
void(float to, float f) WriteCoord = #56;
void(float step) movetogoal = #67;
void(vector a, vector lo, vector hi, vector b, float movetype_, entity ignore) tracebox = #90;
void(entity e, entity ignore) tracetoss = #64;

float queries, hits;	// kept in globals, so that the results are compared too

vector() anywhere =
{
	vector v;
	v_x = random() * 2000 - 1000;
	v_y = random() * 2000 - 1000;
	v_z = random() * 440 + 10;
	return v;
};

// --- explosions and projectiles ---

void() rest = {};

void() explode =
{
	entity e;
	vector push;
	WriteByte(MSG_BROADCAST, SVC_TEMPENTITY);
	WriteByte(MSG_BROADCAST, TE_EXPLOSION);
	WriteCoord(MSG_BROADCAST, self.origin_x);
	WriteCoord(MSG_BROADCAST, self.origin_y);
	WriteCoord(MSG_BROADCAST, self.origin_z);
	e = findradius(self.origin, 200);
	while (e)
	{
		if (e != self && (e.movetype == MOVETYPE_WALK || e.movetype == MOVETYPE_STEP || e.movetype == MOVETYPE_BOUNCE))
		{
			traceline(self.origin, e.origin, 1, self);
			if (trace_fraction == 1)
			{
				push = normalize(e.origin - self.origin + '0 0 24');
				e.velocity = e.velocity + push * (400 - vlen(e.origin - self.origin));
				if (e.flags & FL_ONGROUND)
					e.flags = e.flags - FL_ONGROUND;
			}
		}
		e = e.chain;
	}
	remove(self);
};

void() missile_touch =
{
	if (other.solid == SOLID_TRIGGER || other == self.owner)
		return;
	explode();
};

void() grenade_touch =
{
	if (other.flags & FL_MONSTER)
		explode();
};

void(float grenade) fire =
{
	entity m;
	makevectors(self.v_angle);
	m = spawn();
	m.owner = self;
	m.classname = "missile";
	m.solid = SOLID_BBOX;
	setmodel(m, "*4");
	setsize(m, '-4 -4 -4', '4 4 4');
	setorigin(m, self.origin + v_forward * 16 + '0 0 16');
	if (grenade)
	{
		m.movetype = MOVETYPE_BOUNCE;
		m.velocity = v_forward * 600 + v_up * 200;
		m.avelocity = '300 200 100';
		m.touch = grenade_touch;
		tracetoss(m, self);
		hits = hits + trace_fraction;
	}
	else
	{
		m.movetype = MOVETYPE_FLYMISSILE;
		m.velocity = aim(self, 1000) * 1000;
		m.effects = 8; // EF_DIMLIGHT
		m.touch = missile_touch;
	}
	m.think = explode;
	m.nextthink = time + 2.5;
};

void() shotgun =
{
	float i;
	vector dir;
	makevectors(self.v_angle);
	for (i = 0; i < 6; i = i + 1)
	{
		dir = v_forward + v_right * (random() - 0.5) * 0.2 + v_up * (random() - 0.5) * 0.2;
		traceline(self.origin + '0 0 16', self.origin + dir * 2048, i > 2, self);
		if (trace_fraction < 1)
		{
			hits = hits + 1;
			WriteByte(MSG_BROADCAST, SVC_TEMPENTITY);
			WriteByte(MSG_BROADCAST, TE_GUNSHOT);
			WriteCoord(MSG_BROADCAST, trace_endpos_x);
			WriteCoord(MSG_BROADCAST, trace_endpos_y);
			WriteCoord(MSG_BROADCAST, trace_endpos_z);
		}
	}
};

// --- things on the map ---

void() ball_touch =
{
	self.count = self.count + 1;
	if (vlen(self.velocity) < 60)
	{
		self.velocity = '0 0 500';
		self.velocity_x = random() * 600 - 300;
		self.velocity_y = random() * 600 - 300;
	}
};

void(vector org, float kind) make_ball =
{
	entity b;
	b = spawn();
	b.classname = "ball";
	b.movetype = kind;
	b.solid = SOLID_BBOX;
	setmodel(b, "*3");
	setsize(b, '-10 -10 -10', '10 10 10');
	setorigin(b, org);
	b.velocity_x = random() * 800 - 400;
	b.velocity_y = random() * 800 - 400;
	b.velocity_z = random() * 300;
	b.avelocity = '100 150 200';
	b.touch = ball_touch;
};

void() monster_think =
{
	self.nextthink = time + 0.1;
	self.frame = self.frame + 1;
	if (self.goalentity == world)
	{
		self.goalentity = checkclient();
		if (self.goalentity == world)
			return;
	}
	self.enemy = self.goalentity;
	self.count = self.count + checkbottom(self);
	if (random() < 0.15)
		walkmove(random() * 360, 12);
	else
		movetogoal(12);
	if (random() < 0.05 && (self.flags & FL_ONGROUND))
	{
		self.flags = self.flags - FL_ONGROUND;
		self.velocity = '0 0 270';
	}
};

void() monster_start =
{
	droptofloor();
	self.think = monster_think;
	self.nextthink = time + 0.1 + random() * 0.1;
};

void(vector org) make_monster =
{
	entity m;
	m = spawn();
	m.classname = "monster";
	m.movetype = MOVETYPE_STEP;
	m.solid = SOLID_SLIDEBOX;
	m.flags = FL_MONSTER;
	setmodel(m, "*3");
	setsize(m, '-16 -16 -24', '16 16 40');
	setorigin(m, org);
	m.health = 100;
	m.takedamage = 2;
	m.yaw_speed = 20;
	m.think = monster_start;
	m.nextthink = time + 0.2;
};

void() lift_think =
{
	self.count = 1 - self.count;
	self.velocity = '0 0 60';
	if (self.count)
		self.velocity = '0 0 -60';
	self.nextthink = self.ltime + 3;
};

void() lift_blocked = { other.count = other.count + 1; };

void() jumppad_touch =
{
	if (other.movetype != MOVETYPE_WALK && other.movetype != MOVETYPE_STEP && other.movetype != MOVETYPE_BOUNCE)
		return;
	other.velocity_z = 450;
	if (other.flags & FL_ONGROUND)
		other.flags = other.flags - FL_ONGROUND;
};

void() worldspawn =
{
	entity e;
	float i;

	e = spawn();
	e.classname = "lift";
	e.movetype = MOVETYPE_PUSH;
	e.solid = SOLID_BSP;
	setmodel(e, "*1");
	e.think = lift_think;
	e.blocked = lift_blocked;
	e.nextthink = 1;

	e = spawn();
	e.classname = "rotator";
	e.movetype = MOVETYPE_PUSH;
	e.solid = SOLID_BSP;
	setorigin(e, '-500 500 60');
	setmodel(e, "*2");
	e.avelocity = '0 40 0';
	e.think = rest;
	e.blocked = lift_blocked;
	e.nextthink = 1000000;

	e = spawn();
	e.classname = "jumppad";
	e.solid = SOLID_TRIGGER;
	setsize(e, '-64 -64 0', '64 64 16');
	setorigin(e, '-200 -700 0');
	e.touch = jumppad_touch;

	for (i = 0; i < 16; i = i + 1)
		make_ball(anywhere(), MOVETYPE_BOUNCE);
	for (i = 0; i < 4; i = i + 1)
		make_ball(anywhere(), MOVETYPE_BOUNCEMISSILE);
	for (i = 0; i < 8; i = i + 1)
	{
		vector v;
		v = anywhere();
		v_z = 200;
		make_monster(v);
	}
};

void() StartFrame =
{
	float i;
	vector a, b;
	for (i = 0; i < 12; i = i + 1)
	{
		a = anywhere();
		b = anywhere();
		if (i < 4)
			traceline(a, b, i, world); // normal, no monsters, missile, world only
		else if (i < 6)
			traceline(a, b, 4, world); // hit model
		else
			tracebox(a, '-16 -16 -24', '16 16 32', b, i - 6, world);
		queries = queries + 1;
		hits = hits + trace_fraction + pointcontents(a);
	}
};

// --- the player ---

void() SetNewParms = {};
void() SetChangeParms = {};
void() ClientConnect = {};
void() ClientDisconnect = {};
void() ClientKill = {};

void() PutClientInServer =
{
	self.classname = "player";
	self.health = 100;
	self.takedamage = 2;
	self.movetype = MOVETYPE_WALK;
	self.solid = SOLID_SLIDEBOX;
	self.flags = FL_CLIENT;
	setmodel(self, "*3");
	setsize(self, '-16 -16 -24', '16 16 32');
	setorigin(self, '0 -850 60');
	self.view_ofs = '0 0 22';
	self.angles = '0 90 0';
	self.fixangle = 1;
};

void() PlayerPreThink =
{
	if (self.button2 && (self.flags & FL_ONGROUND))
	{
		self.flags = self.flags - FL_ONGROUND;
		self.velocity_z = self.velocity_z + 270;
	}
};

void() PlayerPostThink =
{
	if (self.button0 && time > self.attack_finished)
	{
		self.attack_finished = time + 0.4;
		self.count = self.count + 1;
		if (self.count > 2)
			self.count = 0;
		if (self.count)
			fire(self.count - 1);
		else
			shotgun();
	}
};
