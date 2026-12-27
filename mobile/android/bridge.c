// The Rust host, its direct scene buffer and all callbacks belong to the UI thread.
#include <jni.h>
#include <android/bitmap.h>
#include <stdatomic.h>
#include <stdint.h>

extern void rg_init(int, int), rg_destroy(void);
extern void rg_touch_feel(int);
extern void rg_pen(float);
extern int rg_touch(uint32_t, int, float, float, double), rg_insets(float, float, float, float, float);
extern float rg_touch_info(int);
extern int rg_event(int,float,float,float,float,int), rg_resize(float,float,float,int);
extern int rg_frame(void), rg_size(void), rg_access_size(void), rg_clip_size(void);
extern const uint8_t *rg_data(void), *rg_access(void), *rg_clip(void);
extern uint8_t *rg_buffer(int), *rg_route(uint32_t);
extern void rg_connect(void (*)(uint32_t, int32_t, uint32_t, double, double, const uint8_t *, uint32_t),
    double (*)(uint32_t, int32_t, double), void (*)(void));

static _Thread_local JNIEnv *ui;
static _Thread_local jclass bridge;
static _Thread_local jmethodID measure, asked, played;

static jbyteArray copy_bytes(JNIEnv *env, const uint8_t *data, int len) {
    jbyteArray result = (*env)->NewByteArray(env, len);
    if (result && len) (*env)->SetByteArrayRegion(env, result, 0, len, (const jbyte *)data);
    return result;
}

float rg_measure(const uint8_t *data, int len, float size, int weight) {
    if (!ui || (*ui)->ExceptionCheck(ui)) return 0;
    jbyteArray text = copy_bytes(ui, data, len);
    if (!text) return 0;
    float width = (*ui)->CallStaticFloatMethod(ui, bridge, measure, text, size, weight);
    (*ui)->DeleteLocalRef(ui, text);
    return width;
}

// What Rust asks of the app. Java posts it, so nothing enters Rust again before this returns.
static void ask(uint32_t number, int32_t what, uint32_t id, double a, double b, const uint8_t *data, uint32_t len) {
    if (!ui || (*ui)->ExceptionCheck(ui)) return;
    jbyteArray bytes = copy_bytes(ui, data, (int)len);
    if (!bytes) return;
    (*ui)->CallStaticVoidMethod(ui, bridge, asked, (jint)number, what, (jint)id, a, b, bytes);
    (*ui)->DeleteLocalRef(ui, bytes);
}
static double play(uint32_t id, int32_t what, double value) {
    if (!ui || (*ui)->ExceptionCheck(ui)) return 0;
    return (*ui)->CallStaticDoubleMethod(ui, bridge, played, (jint)id, what, value);
}

// Any thread. Many wakes before the next turn of the UI thread are one.
static JavaVM *machine;
static jclass shared;
static jmethodID woken;
static atomic_int pending;
static void wake(void) {
    if (!machine || atomic_exchange(&pending, 1)) return;
    JNIEnv *env;
    int known = (*machine)->GetEnv(machine, (void **)&env, JNI_VERSION_1_6) == JNI_OK;
    if (!known && (*machine)->AttachCurrentThread(machine, &env, NULL) != JNI_OK) return;
    (*env)->CallStaticVoidMethod(env, shared, woken);
    if (!known) (*machine)->DetachCurrentThread(machine);
}

#define NATIVE(name) Java_org_rustygui_gallery_Native_##name
#define UNUSED __attribute__((unused))

// One instance is live per UI thread. A new activity may start before the old one is destroyed.
static _Thread_local jint generation;

JNIEXPORT jint JNICALL NATIVE(init)(JNIEnv *env, jclass cls, jboolean dark, jboolean reduced,
    jbyteArray route) {
    measure = (*env)->GetStaticMethodID(env, cls, "measure", "([BFI)F");
    asked = (*env)->GetStaticMethodID(env, cls, "asked", "(IIIDD[B)V");
    played = (*env)->GetStaticMethodID(env, cls, "played", "(IID)D");
    if (!measure || !asked || !played) return 0;
    if (!machine) {
        woken = (*env)->GetStaticMethodID(env, cls, "woken", "()V");
        shared = (*env)->NewGlobalRef(env, cls);
        if (!woken || !shared || (*env)->GetJavaVM(env, &machine) != JNI_OK) return 0;
    }
    if (bridge) (*env)->DeleteGlobalRef(env, bridge);
    bridge = (*env)->NewGlobalRef(env, cls);
    if (!bridge) return 0;
    ui = env;
    rg_connect(ask, play, wake);
    int len = (*env)->GetArrayLength(env, route);
    uint8_t *to = len ? rg_route((uint32_t)len) : NULL;
    if (to) (*env)->GetByteArrayRegion(env, route, 0, len, (jbyte *)to);
    rg_init(dark, reduced);
    rg_touch_feel(1);
    return ++generation;
}

// Before the work of a wake, so that a later one asks again.
JNIEXPORT void JNICALL NATIVE(woke)(JNIEnv *env UNUSED, jclass cls UNUSED) { atomic_store(&pending, 0); }

JNIEXPORT void JNICALL NATIVE(destroy)(JNIEnv *env, jclass cls UNUSED, jint token) {
    if (token != generation || !bridge) return;
    rg_destroy();
    (*env)->DeleteGlobalRef(env, bridge);
    ui = NULL;
    bridge = NULL;
}

JNIEXPORT jint JNICALL NATIVE(event)(JNIEnv *env, jclass cls UNUSED, jint kind,
    jfloat x, jfloat y, jfloat a, jfloat b, jint mods, jbyteArray text) {
    if (text) {
        int len = (*env)->GetArrayLength(env, text);
        if (len > 1024 * 1024) return 0;
        if (len) {
            uint8_t *dest = rg_buffer(len);
            if (!dest) return 0;
            (*env)->GetByteArrayRegion(env, text, 0, len, (jbyte *)dest);
            if ((*env)->ExceptionCheck(env)) return 0;
        }
    }
    return rg_event(kind, x, y, a, b, mods);
}

JNIEXPORT void JNICALL NATIVE(pen)(JNIEnv *env UNUSED, jclass cls UNUSED, jfloat pressure) {
    rg_pen(pressure);
}
JNIEXPORT jint JNICALL NATIVE(touch)(JNIEnv *env UNUSED, jclass cls UNUSED, jint finger, jint phase,
    jfloat x, jfloat y, jdouble time) {
    return rg_touch((uint32_t)finger, phase, x, y, time);
}
JNIEXPORT jfloat JNICALL NATIVE(touchInfo)(JNIEnv *env UNUSED, jclass cls UNUSED, jint what) {
    return rg_touch_info(what);
}
JNIEXPORT jint JNICALL NATIVE(insets)(JNIEnv *env UNUSED, jclass cls UNUSED, jfloat top, jfloat right,
    jfloat bottom, jfloat left, jfloat keyboard) {
    return rg_insets(top, right, bottom, left, keyboard);
}

JNIEXPORT jint JNICALL NATIVE(resize)(JNIEnv *env UNUSED, jclass cls UNUSED,
    jfloat width, jfloat height, jfloat scale, jboolean compact) {
    return rg_resize(width, height, scale, compact);
}

JNIEXPORT jint JNICALL NATIVE(frame)(JNIEnv *env UNUSED, jclass cls UNUSED) {
    return rg_frame();
}

JNIEXPORT jobject JNICALL NATIVE(commands)(JNIEnv *env, jclass cls UNUSED) {
    return (*env)->NewDirectByteBuffer(env, (void *)rg_data(), rg_size());
}

JNIEXPORT jbyteArray JNICALL NATIVE(access)(JNIEnv *env, jclass cls UNUSED) {
    return copy_bytes(env, rg_access(), rg_access_size());
}

JNIEXPORT jbyteArray JNICALL NATIVE(clipboard)(JNIEnv *env, jclass cls UNUSED) {
    return copy_bytes(env, rg_clip(), rg_clip_size());
}

extern int rg_save(void);
extern const uint8_t *rg_saved(void);

JNIEXPORT jbyteArray JNICALL NATIVE(save)(JNIEnv *env, jclass cls UNUSED) {
    int size = rg_save();
    return copy_bytes(env, rg_saved(), size);
}

extern int rg_access_revision(void), rg_texture_size(int);
extern const uint8_t *rg_texture(int);

JNIEXPORT jint JNICALL NATIVE(revision)(JNIEnv *env UNUSED, jclass cls UNUSED) {
    return rg_access_revision();
}

// Convert straight-alpha RGBA directly into the platform bitmap, once per
// texture. All Rust borrows end synchronously before the next frame.
JNIEXPORT jboolean JNICALL NATIVE(upload)(JNIEnv *env, jclass cls UNUSED, jobject target,
    jint id, jobject data, jint offset) {
    AndroidBitmapInfo info;
    if (AndroidBitmap_getInfo(env, target, &info) != ANDROID_BITMAP_RESULT_SUCCESS ||
        info.format != ANDROID_BITMAP_FORMAT_RGBA_8888) return JNI_FALSE;
    const uint8_t *src;
    if (data) {
        jlong length = (*env)->GetDirectBufferCapacity(env, data);
        if (offset < 0 || (jlong)info.width * info.height * 4 > length - offset) return JNI_FALSE;
        src = (*env)->GetDirectBufferAddress(env, data);
        if (!src) return JNI_FALSE;
        src += offset;
    } else {
        if ((jlong)info.width * info.height * 4 != rg_texture_size(id)) return JNI_FALSE;
        src = rg_texture(id);
        if (!src) return JNI_FALSE;
    }
    void *dest;
    if (AndroidBitmap_lockPixels(env, target, &dest) != ANDROID_BITMAP_RESULT_SUCCESS)
        return JNI_FALSE;
    for (uint32_t y = 0; y < info.height; ++y) {
        uint8_t *row = (uint8_t *)dest + y * info.stride;
        for (uint32_t x = 0; x < info.width; x++, row += 4, src += 4) {
            unsigned alpha = src[3];
            row[0] = (src[0]*alpha + 127)/255;
            row[1] = (src[1]*alpha + 127)/255;
            row[2] = (src[2]*alpha + 127)/255;
            row[3] = alpha;
        }
    }
    return AndroidBitmap_unlockPixels(env, target) == ANDROID_BITMAP_RESULT_SUCCESS;
}

extern int rg_document_size(void), rg_selection(int edge), rg_editor_kind(void);
extern unsigned rg_editor_id(void), rg_document_revision(void);
extern const uint8_t *rg_document(void);

JNIEXPORT jint JNICALL NATIVE(editorId)(JNIEnv *env UNUSED, jclass cls UNUSED) {
    return (jint)rg_editor_id();
}
JNIEXPORT jint JNICALL NATIVE(editorKind)(JNIEnv *env UNUSED, jclass cls UNUSED) {
    return rg_editor_kind();
}
JNIEXPORT jint JNICALL NATIVE(documentRevision)(JNIEnv *env UNUSED, jclass cls UNUSED) {
    return (jint)rg_document_revision();
}
JNIEXPORT jint JNICALL NATIVE(selection)(JNIEnv *env UNUSED, jclass cls UNUSED, jint edge) {
    return rg_selection(edge);
}
JNIEXPORT jbyteArray JNICALL NATIVE(document)(JNIEnv *env, jclass cls UNUSED) {
    if (!rg_editor_id() || rg_selection(0) < 0) return NULL;
    return copy_bytes(env, rg_document(), rg_document_size());
}
