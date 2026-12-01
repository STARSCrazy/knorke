#ifndef KNORKE_NAV_H
#define KNORKE_NAV_H

/* Knorke navigation C interface (knorke_nav.dll / libknorke_nav.so), ADR 0035.
 *
 * A subset of the Sagax C interface (sagax.h, SX_API_VERSION 16) with the same
 * names, structs and numbers: path search on square and hex grids with levels
 * (sx_nav) and utility decisions (sx_decider). A host written for sagax.h that
 * uses only these functions swaps the library and this header. Everything else
 * of sagax.h (flow fields, D* Lite, formations, sx_grid, perception, memory,
 * crews, squads, missions, ...) is not here.
 *
 * The game keeps its map; the library asks it through callbacks (sx_map). All
 * numbers are integers.
 *
 * Conventions:
 *   - Every handle has sx_<name>_new and sx_<name>_free.
 *   - Errors are negative and only the SX_ERROR_* constants (a null pointer,
 *     a number out of range, ...). How a search ended is in sx_result.status,
 *     never in the return value.
 *   - Enum parameters (SX_GRID_*, SX_OUT_*, ...) are uint32_t.
 *   - Lists of a way always begin with the start and end at the last cell.
 *
 * Memory: sx_nav_new reserves the search for rules.node_capacity cells. The
 * first search on a handle allocates a few small buffers (its goal list);
 * after that a search within the capacity, with no more goals than before,
 * allocates nothing. The same holds for sx_decider_decide after its first
 * call with as many candidates.
 * Threads: one handle per thread; callbacks run on the calling thread, inside
 * the call, and must not call back into the same handle.
 * Determinism: the same calls with the same callback answers give the same
 * results on every machine. The library uses no global random numbers. */

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The Sagax value; only the functions in this header are there. */
#define SX_API_VERSION 16

typedef struct sx_point {
	int32_t x, y, level;
} sx_point;

/* ---- the game's map ------------------------------------------------------ */

/* Can a walker go from cell x, y on level into the neighbour x + dx, y + dy
 * (dx, dy in -1..1)? Return the level he arrives on (>= 0), or -1.
 * Hex grids: dx, dy is the offset of one of the six neighbour cells (which
 * pairs occur depends on the row or column, see SX_GRID_HEX_*). */
typedef int32_t (*sx_step_fn)(void *context, int32_t x, int32_t y, int32_t level, int32_t dx, int32_t dy);

/* Extra cost of the move from (x, y, level) to (to_x, to_y, to_level), on top
 * of the rules' step cost (danger, rough ground). Return -1 to forbid it. */
typedef int32_t (*sx_move_cost_fn)(void *context, int32_t x, int32_t y, int32_t level,
	int32_t to_x, int32_t to_y, int32_t to_level);

/* Optional: every neighbour of one cell in one call, as step (or start_step
 * if from_start is 1) would answer. offsets holds count pairs dx, dy; write
 * levels[i] for pair i (-1: no). Saves calls only; answers must match step. */
typedef void (*sx_steps_fn)(void *context, int32_t x, int32_t y, int32_t level, int32_t from_start,
	int32_t count, const int32_t *offsets, int32_t *levels);

typedef struct sx_map {
	sx_step_fn step;            /* required */
	sx_step_fn start_step;      /* moves off the start cell (walker not in the
	                             * middle of it); 0: step. With it, turning and
	                             * smoothed lists keep the first cell after the
	                             * start. */
	sx_move_cost_fn move_cost;  /* 0: no extra costs */
	sx_steps_fn steps;          /* 0: ask step for each neighbour */
	void *context;              /* passed to all callbacks */
} sx_map;

/* ---- rules --------------------------------------------------------------- */

#define SX_GRID_SQUARE      0
#define SX_GRID_HEX_ODD_R   1   /* pointy top, odd rows shifted right */
#define SX_GRID_HEX_EVEN_R  2   /* pointy top, even rows shifted right */
#define SX_GRID_HEX_ODD_Q   3   /* flat top, odd columns shifted down */
#define SX_GRID_HEX_EVEN_Q  4   /* flat top, even columns shifted down */

#define SX_FOUR_WAYS    1u  /* square: only straight moves */
#define SX_CUT_CORNERS  2u  /* square: diagonal past a blocked side neighbour */

typedef struct sx_rules {
	uint32_t grid;              /* SX_GRID_* */
	uint32_t flags;             /* SX_FOUR_WAYS, SX_CUT_CORNERS (square only) */
	int32_t cost_straight;      /* > 0, e.g. 10 or 256; hex: every step */
	int32_t cost_diagonal;      /* square: > 0, e.g. 14 or 362; hex: ignored */
	int32_t node_capacity;      /* > 0: cells one search may touch, e.g. 32768 */
	int32_t smooth_max_extra;   /* smoothing may cross cells whose move_cost is
	                             * at most this (0: only cells without extra) */
} sx_rules;

/* Ready-made costs. There is no default: every game picks one. */
#define SX_PRESET_OCTILE    1u  /* straight 10, diagonal 14 (hex: every step 10) */
#define SX_PRESET_TABLETOP  2u  /* straight 1, diagonal 1 (hex: every step 1) */

/* Fills out with rules for grid (SX_GRID_*) and the costs of preset
 * (SX_PRESET_*; 0 is no preset): flags 0, node_capacity 32768,
 * smooth_max_extra 0. Returns 0, or SX_ERROR_ARGUMENT for an unknown grid or
 * preset or a null out. */
int32_t sx_rules_default(uint32_t grid, uint32_t preset, sx_rules *out);

/* ---- results ------------------------------------------------------------- */

#define SX_IDLE         0   /* no search yet */
#define SX_RUNNING      1   /* budget used up; the best way so far is written
                             * (this subset has no _continue: search again) */
#define SX_FOUND        2   /* the goal was reached */
#define SX_PARTIAL      3   /* goal unreachable; way to the closest cell */
#define SX_UNREACHABLE  4   /* goal unreachable, nothing closer than the start */
#define SX_DONE         5   /* area complete (not used by this subset) */

typedef struct sx_result {
	int32_t status;             /* SX_IDLE ... SX_DONE */
	int32_t cells;              /* cells of the whole way (start included),
	                             * also when fewer were written */
	int32_t cost;               /* cost of the way */
	int32_t expanded;           /* cells expanded since the search began */
	int32_t node_limit_hit;     /* 1: node_capacity was too small */
} sx_result;

/* How a way is written. */
#define SX_OUT_CELLS   0   /* every cell */
#define SX_OUT_TURNS   1   /* start, each cell where direction or level
                            * changes, last cell: straight between them */
#define SX_OUT_SMOOTH  2   /* start, corners of straight lines at any angle,
                            * last cell; lines only cross cells the walker can
                            * step into on the same level (see
                            * smooth_max_extra), so they never cut walls */

#define SX_ANY_LEVEL  (-1)  /* goal level: any */

#define SX_ERROR_ARGUMENT  (-1) /* a pointer is 0 or a number is out of range */
#define SX_ERROR_INTERNAL  (-2) /* a bug in the library; please report */

/* budget: cells to expand at most in this call; 0 = unlimited. */

uint32_t sx_api_version(void);

/* ---- sx_nav: paths -------------------------------------------------------- */

typedef struct sx_nav sx_nav;

/* 0 if the rules are invalid. */
sx_nav *sx_nav_new(const sx_rules *rules);
void sx_nav_free(sx_nav *nav);

/* Searches a way from start to the cheapest of goal_count goals (a goal
 * level may be SX_ANY_LEVEL) and writes it as output into points: points[0]
 * is the start, max_points counts it. Returns how many points were written.
 * Several goals, e.g. every exit of a map, cost one search. If no goal can
 * be reached the way leads to the reachable cell closest to one (SX_PARTIAL;
 * with more than 16 goals that guess is lost). On SX_RUNNING the best way so
 * far is written. result may be 0. */
int32_t sx_nav_find_path(sx_nav *nav, const sx_map *map, sx_point start,
	const sx_point *goals, int32_t goal_count,
	int32_t budget, uint32_t output, sx_point *points, int32_t max_points, sx_result *result);

/* ---- decisions ------------------------------------------------------------ */

/* Utility AI: score every pair of option and target, choose one. All
 * integer: 0..1 is 0..SX_ONE. Same inputs and seed give the same choice on
 * every machine. No global random numbers; the seed comes from the game.
 * Equal scores: the smaller candidate index wins. */
#define SX_ONE 65535u

/* t = (input - min) / (max - min) clamped to 0..1 (max <= min: 1 if
 * input >= max, else 0). */
#define SX_CURVE_LINEAR            0   /* t */
#define SX_CURVE_INVERSE           1   /* 1 - t */
#define SX_CURVE_QUADRATIC         2   /* t * t */
#define SX_CURVE_INVERSE_QUADRATIC 3   /* (1 - t) * (1 - t) */
#define SX_CURVE_STEP              4   /* 1 if input >= min */
#define SX_CURVE_INVERSE_STEP      5   /* 1 if input < min */
#define SX_CURVE_S_CURVE           6   /* 3t^2 - 2t^3: soft threshold */
#define SX_CURVE_INVERSE_S_CURVE   7   /* 1 - s-curve */
#define SX_CURVE_ROOT              8   /* sqrt(t): early values already count */
#define SX_CURVE_CUBIC             9   /* t^3: only the top counts */

#define SX_PICK_BEST     0   /* highest score */
#define SX_PICK_WEIGHTED 1   /* among the top best, by chance in proportion to score */
#define SX_PICK_UNIFORM  2   /* among the top best, each equally likely */

typedef struct sx_decider sx_decider;

typedef struct sx_consideration {
	uint32_t input;             /* index into the candidate's row of inputs */
	uint32_t curve;             /* SX_CURVE_* */
	int32_t min, max;
} sx_consideration;

typedef struct sx_candidate {
	uint32_t option;            /* from sx_decider_add_option */
	uint32_t target;            /* the game's own number, carried along */
} sx_candidate;

typedef struct sx_choice {
	int32_t candidate;          /* index, -1 for none */
	uint32_t score;
} sx_choice;

sx_decider *sx_decider_new(void);
void sx_decider_free(sx_decider *decider);
/* weight: SX_ONE = 1.0, more allowed. Returns the option number (0, 1, ...). */
int32_t sx_decider_add_option(sx_decider *decider, uint32_t weight);
/* The factors of an option are multiplied (0 rules out), compensated for
 * their number, then times the weight. Returns 0. */
int32_t sx_decider_add_consideration(sx_decider *decider, uint32_t option,
                                     const sx_consideration *consideration);
/* inputs: one row of stride raw numbers per candidate. pick: SX_PICK_*,
 * top: how many of the best take part (0 all). scores (count, or 0) gets
 * every score. Returns 1 if chosen, 0 if every score is 0,
 * SX_ERROR_ARGUMENT for bad arguments (also an option or input that does
 * not exist). */
int32_t sx_decider_decide(sx_decider *decider, const sx_candidate *candidates,
                          int32_t count, const int32_t *inputs, int32_t stride,
                          uint32_t pick, uint32_t top, uint64_t seed,
                          uint32_t *scores, sx_choice *choice);

/* What a decision did (sx_decider_set_trace): per candidate its factors and
 * its score, then RANKED when the ranks are mixed, then the winner. Fields
 * that do not apply to the kind are 0. */
#define SX_DECIDE_TRACE_FACTOR 1   /* consideration of candidate read input, gave value */
#define SX_DECIDE_TRACE_SCORED 2   /* candidate scored score; product before the weight;
                                    * cooled 1 if a cooldown forced the score to 0 */
#define SX_DECIDE_TRACE_CHOSEN 3   /* candidate won with score */
#define SX_DECIDE_TRACE_RANKED 4   /* mixed ranks: only candidates of rank take part */

typedef struct sx_decide_trace {
	uint32_t kind;              /* SX_DECIDE_TRACE_* */
	int32_t candidate;          /* FACTOR, SCORED, CHOSEN */
	int32_t consideration;      /* FACTOR */
	int32_t input;              /* FACTOR: the raw input */
	uint32_t value;             /* FACTOR: the factor after its pull */
	uint32_t score;             /* SCORED, CHOSEN */
	uint32_t product;           /* SCORED */
	uint32_t rank;              /* RANKED */
	uint8_t cooled;             /* SCORED */
} sx_decide_trace;

/* Only candidates of the highest rank that still scores above 0 are chosen
 * from (e.g. 2 emergency, 1 combat, 0 idle). Default 0. */
int32_t sx_decider_set_rank(sx_decider *decider, uint32_t option, uint32_t rank);
/* The action going on now scores times (1 + bonus / SX_ONE); null for none. */
int32_t sx_decider_set_current(sx_decider *decider, const sx_candidate *current, uint32_t bonus);

/* trace gets every record of the following sx_decider_decide calls, with
 * context, synchronously on the calling thread; the record is valid only
 * during the callback. NULL turns it off (the default). trace must not call
 * any function on the same decider. Returns 0. */
typedef void (*sx_decide_trace_fn)(void *context, const sx_decide_trace *trace);
int32_t sx_decider_set_trace(sx_decider *decider, sx_decide_trace_fn trace, void *context);

#ifdef __cplusplus
}
#endif

#endif /* KNORKE_NAV_H */
