# WorkManager, which the AdMob SDK pulls in (play-services-ads -> work-runtime
# 2.7.0 -> room-runtime 2.2.5), is started by androidx.startup before any of
# our code runs. Both libraries find classes by name and call their no-arg
# constructors reflectively, but the keep rules they ship name the classes
# without their members:
#
#   -keep class * extends androidx.room.RoomDatabase
#   -keep class * extends androidx.work.InputMerger
#
# R8 in full mode — the default since AGP 8 — does not keep a constructor
# nothing calls directly, so the release build shipped WorkDatabase_Impl with
# none and every launch died in InitializationProvider with "Failed to create
# an instance of androidx.work.impl.WorkDatabase". Debug builds skip R8, which
# is why only release crashed.

-keep class * extends androidx.room.RoomDatabase {
    <init>();
}

-keep class * extends androidx.work.InputMerger {
    public <init>();
}

# ML Kit text recognition has the same trap. Its components are found through
# manifest metadata and built by calling each registrar's no-arg constructor
# reflectively. The class names survive, because the manifest names them, but
# R8 removed the constructors of CommonComponentRegistrar,
# VisionCommonRegistrar and TextRegistrar (see mapping/release/usage.txt). No
# text component was ever registered, and recognition on a phone failed with
# "Attempt to invoke virtual method 'java.lang.Class
# java.lang.Object.getClass()' on a null object reference".
#
# Every registrar is kept, not only those three, so a script model or ML Kit
# module added later cannot fail the same way.

-keep class * implements com.google.firebase.components.ComponentRegistrar {
    public <init>();
}
