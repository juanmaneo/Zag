const char *zag_c_arch(void) {
#if defined(__aarch64__)
    return "aarch64";
#else
    return "other";
#endif
}
