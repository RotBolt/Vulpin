tasks.register("trailReport") {
    doLast {
        println("Waiting for trail observations…")
        Thread.sleep(60000)
    }
}
