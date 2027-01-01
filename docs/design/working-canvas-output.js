"use strict";

window.canvasOutput = (() => {
  const reports = new Set(["build", "git", "kotlin", "terminal"]);
  const scroll = new Map();
  const terminalLimit = 800;
  const subjects = [
    "Add map tile cache diagnostics", "Tune trail card preview fixtures", "Update offline route metadata",
    "Cover distance formatting in shared tests", "Split map styling from route state",
    "Document camera bounds for saved trails", "Refresh trail search snapshots",
  ];

  function history() {
    return Array.from({length: 240}, (_, index) =>
      ((240 - index) * 9373).toString(16).padStart(7, "0") + " " + subjects[index % subjects.length]);
  }

  function commitDiff() {
    return Array.from({length: 24}, (_, index) => {
      const tile = "TileCache" + (index + 1);
      const path = "shared/src/commonTest/kotlin/trails/maps/offline/" + tile + "Test.kt";
      return [
        "diff --git a/" + path + " b/" + path,
        "--- a/" + path, "+++ b/" + path, "@@ -84,5 +84,6 @@ class " + tile + "Test {",
        "     @Test fun usesLatestOfflineSnapshot() {",
        "         val route = sampleRoute()",
        "-        val snapshot = cache.find(route.id)",
        "+        val snapshot = cache.latestSnapshot(route.id)",
        "+        assertEquals(route.id, snapshot.routeId)",
        "         assertTrue(snapshot.isAvailableOffline)",
        "     }", "",
      ].join("\n");
    }).join("\n");
  }
  function gradle(variant, status) {
    const task = ":app:assemble" + variant[0].toUpperCase() + variant.slice(1);
    const items = ["Checking resource inputs", "Resolving compile classpath", "Analyzing Kotlin source sets", "Reading incremental snapshots"];
    const path = " · shared/src/commonMain/kotlin/trails/maps/offline/TileCacheRepository.kt · input ";
    const lines = ["$ ./gradlew " + task, "> Configure project :shared",
      ...Array.from({length: status === "running" ? 160 : 420}, (_, i) =>
        "[Gradle Worker] " + items[i % items.length] + path + (i + 1))];
    if (status === "failed") {
      lines.push("> Task :shared:compileKotlinAndroid FAILED",
        "e: shared/src/commonMain/kotlin/trails/Trail.kt:6:26 Unresolved reference: distnaceKm",
        "", "BUILD FAILED");
    } else if (status === "passed") lines.push("> Task " + task, "", "BUILD SUCCESSFUL");
    else if (status === "cancelled") lines.push("", "BUILD CANCELLED");
    return lines;
  }

  function kotlin(inspected, resolved) {
    const lines = ["K2 · shared/commonMain", "Analyzing source packages"];
    for (let i = 0; i < 320; i++) {
      lines.push("[analysis] trails.maps.offline.cache.TileCacheRepository · symbol group " + (i + 1) + " · source set commonMain");
    }
    lines.push("", "Trail.kt:6",
      resolved ? "distanceKm: kotlin.Int · declared by trails.Trail" : "error: unresolved reference distnaceKm",
      inspected ? "Inspection complete" : "Inspect with K2 to refresh the selected expression.");
    return lines;
  }

  function remember(tray) {
    const output = tray.querySelector(".output-scroll");
    if (!output || tray.inert) return;
    scroll.set(output.dataset.output, {
      x: output.scrollLeft, y: output.scrollTop,
      tail: output.scrollTop + output.clientHeight >= output.scrollHeight - 4,
    });
  }

  function restore(tray, before) {
    const output = tray.querySelector(".output-scroll");
    if (!output || output === before) return;
    const key = output.dataset.output;
    const position = scroll.get(key);
    output.scrollLeft = position?.x ?? 0;
    output.scrollTop = position ? position.tail ? output.scrollHeight : position.y : key === "terminal" ? output.scrollHeight : 0;
  }

  return {
    hasReport: tool => reports.has(tool),
    history, commitDiff, gradle, kotlin, remember, restore,
    initialTerminal: () => ["trails % git log --oneline", ...history()],
    terminalLimit,
    clearPositions: () => scroll.clear(),
  };
})();
