# Glance instantiates widget callbacks by class name through their no-arg constructor.
-keep class * implements androidx.glance.appwidget.action.ActionCallback {
    <init>();
}
