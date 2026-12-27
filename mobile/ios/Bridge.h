// Rusty GUI portable ABI v1. Numerical arguments are logical points.
#include <stdint.h>
uint8_t *rg_route(uint32_t length);
void rg_init(int32_t dark, int32_t reduced);
int32_t rg_resize(float width, float height, float scale, int32_t compact);
uint8_t *rg_buffer(int32_t length);
int32_t rg_event(int32_t kind, float x, float y, float a, float b, int32_t modifiers);
// Fingers, with the time of their events in milliseconds. See Touch in mobile/ABI.md.
void rg_pen(float pressure);
int32_t rg_touch(uint32_t finger, int32_t phase, float x, float y, double time);
float rg_touch_info(int32_t what);
void rg_touch_feel(int32_t android);
int32_t rg_insets(float top, float right, float bottom, float left, float keyboard);
int32_t rg_frame(void);
int32_t rg_size(void);
const uint8_t *rg_data(void);
int32_t rg_access_size(void);
const uint8_t *rg_access(void);
int32_t rg_clip_size(void);
const uint8_t *rg_clip(void);
// What is open, for a start after the system ended the app: a size, then the bytes.
int32_t rg_save(void);
const uint8_t *rg_saved(void);
void rg_destroy(void);
float rg_caret(int32_t axis);
const uint8_t *rg_texture(uint32_t id);
uint32_t rg_access_revision(void);
uint32_t rg_editor_id(void);
int32_t rg_editor_kind(void);
uint32_t rg_document_revision(void);
int32_t rg_document_size(void);
const uint8_t *rg_document(void);
int32_t rg_selection(int32_t edge);
int32_t rg_texture_size(uint32_t id);

// What the program asks of this app, and how a thread of the program wakes it. Before rg_init.
typedef void (*rg_request)(uint32_t number, int32_t what, uint32_t id, double a, double b,
                           const uint8_t *data, uint32_t length);
typedef double (*rg_media)(uint32_t id, int32_t what, double value);
typedef void (*rg_wake)(void);
void rg_connect(rg_request request, rg_media media, rg_wake wake);
