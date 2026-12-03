# Change notifications: evaluated, and deliberately not built (yet)

**Question.** Should the monitor tell the person when something changes, without being asked (a service failed, memory ran short, a drive is filling)?

**What was weighed.**

- A monitor that interrupts is a monitor people turn off. The things worth interrupting for are rare; the things that *can* be noticed are many.
- The monitor is not always running. Without the background recorder a notification can only come while its window is open, which is exactly when the person is already looking. With the recorder, a notifier would be a second always-on component, with its own battery cost, for events the Check-up already shows.
- The Check-up already carries a badge on its sidebar entry with the number of things that need attention, and "What changed since yesterday?" says what is new.
- A notification needs a destination. On the Nemo desktop that is the shell's notification service; elsewhere it is whatever the desktop provides. Both are outside what the monitor can verify here.

**Decision.** No notifications in this release. The two things that already do the job without interrupting anyone are the sidebar badge and the daily comparison.

**If it is built later, the rules are:**

1. Off by default; one switch in Settings, with the list of what can notify.
2. Only for states that stay true (a service that is *still* failed after a minute, memory short for ten minutes, a drive below 5 % free), never for a single reading.
3. At most one notification per cause per day; a cause that clears is not announced.
4. The text is the Check-up's own sentence, and the click opens the exact object ("Show me" target), not the page.
5. No notification when the person is looking at the page that shows the same thing.
