/**
 * ATLAS Android Auto - Bridge JNI C tra Kotlin CarAppService e `atlas_ffi.h`
 *
 * Collega `com.atlas.assistant.auto.AtlasCoreBridge` alla libreria condivisa
 * `libatlas_ffi.so` compilata dal crate Rust `atlas-ffi`.
 */

#include <jni.h>
#include <stdint.h>
#include "atlas_ffi.h"

// ============================================================================
// 1. Helper Conversione JNI <-> UTF-8
// ============================================================================

static jstring jstring_da_ffi_e_libera(JNIEnv* env, char* ffi_ptr) {
    if (ffi_ptr == NULL) {
        return (*env)->NewStringUTF(env, "{\"ok\":false,\"error\":\"Puntatore FFI nullo\"}");
    }
    jstring res = (*env)->NewStringUTF(env, ffi_ptr);
    atlas_ffi_string_free(ffi_ptr);
    return res;
}

// ============================================================================
// 2. Metodi JNI Esportati verso AtlasCoreBridge.kt
// ============================================================================

JNIEXPORT jlong JNICALL
Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeInit(
    JNIEnv* env,
    jobject thiz,
    jstring dataDir
) {
    (void)thiz;
    const char* dir_utf8 = dataDir != NULL ? (*env)->GetStringUTFChars(env, dataDir, NULL) : NULL;
    AtlasHandle* handle = atlas_ffi_init(dir_utf8);
    if (dataDir != NULL && dir_utf8 != NULL) {
        (*env)->ReleaseStringUTFChars(env, dataDir, dir_utf8);
    }
    return (jlong)(uintptr_t)handle;
}

JNIEXPORT void JNICALL
Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeFree(
    JNIEnv* env,
    jobject thiz,
    jlong handlePtr
) {
    (void)env;
    (void)thiz;
    if (handlePtr != 0) {
        atlas_ffi_free((AtlasHandle*)(uintptr_t)handlePtr);
    }
}

JNIEXPORT jstring JNICALL
Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeGetCarCards(
    JNIEnv* env,
    jobject thiz,
    jlong handlePtr
) {
    (void)thiz;
    return jstring_da_ffi_e_libera(
        env,
        atlas_ffi_get_car_cards_json((const AtlasHandle*)(uintptr_t)handlePtr)
    );
}

JNIEXPORT jstring JNICALL
Java_com_atlas_assistant_auto_AtlasCoreBridge_nativeQuickAsk(
    JNIEnv* env,
    jobject thiz,
    jlong handlePtr,
    jstring prompt
) {
    (void)thiz;
    const char* prompt_utf8 = prompt != NULL ? (*env)->GetStringUTFChars(env, prompt, NULL) : NULL;
    char* res = atlas_ffi_quick_ask_json((const AtlasHandle*)(uintptr_t)handlePtr, prompt_utf8);
    if (prompt != NULL && prompt_utf8 != NULL) {
        (*env)->ReleaseStringUTFChars(env, prompt, prompt_utf8);
    }
    return jstring_da_ffi_e_libera(env, res);
}
