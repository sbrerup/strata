# How Strata should feel

This page says how the editor is meant to feel in the hand, how that is checked and what was measured. For the keys, see the [controls](README.md#editor-controls).

## The rules

**Building**

- **What you see is what a click does.** The preview shows the exact blocks: direction, half, both parts of a door, every mirrored copy.
- **The block under the pointer is the one that counts.** A click goes through a gap in a fence or past a slab to what is behind it, as your eye does.
- **A blocked place says why**, beside the pointer, before you click. Nothing is placed in part.
- **One drag is one undo step.** **Esc** or **Ctrl+Z** during a drag cancels it, and older steps stay.
- **An unsteady hand does no harm.** A drag stays on its surface. From the edge of a floor it stays at the height of that floor.
- **After a click you see your block.** The next preview waits until the pointer moves. A click right away still counts.
- **Large changes show themselves first.** The preview follows every setting, and only the button at the bottom changes the build.

**Moving**

- **The view moves on every refresh of the screen**, also at 144 Hz and more.
- **The mouse turns the view directly.** There is no smoothing and no acceleration. While you turn, the pointer is hidden, and it comes back where it was.
- **The wheel glides.** In Free cam it flies forward and back. With the other cameras it zooms, and what is under the pointer stays there.
- **Flying and Play take the same time at any frame rate.**

**The window**

- **Work never waits for a file, a picture or an agent.** They run beside the window.
- **Keys go where you type.** While a search field has the keys, letters do not build. **Esc** gives the keys back to the view.
- **Nothing jumps.** Lists, buttons and numbers keep their place while values change.
- **Nothing gets lost.** Closing, opening and dropping a file ask first. A crash leaves a recovery copy.
- **When nothing moves, nothing is drawn**, so an idle Strata costs almost no power.
- **View → Reduce motion** turns off the small animations. **M** turns off the sounds.

## How it is checked

All tests run without a window with `cargo test --workspace`. A robot uses the whole editor with made-up mouse and key events.

| Test | What it proves |
| --- | --- |
| [feel.rs](crates/app/tests/gui/feel.rs) | Keys of other keyboards, quick clicks, held buttons, focus, idling, small windows |
| [building.rs](crates/app/tests/gui/building.rs), [guides.rs](crates/app/tests/gui/guides.rs) | The steps of the tutorial and the README, done as written |
| [tools.rs](crates/edit/tests/tools.rs) | Every tool: faces, slabs, corners, hinges, mirrors, planes, drags with a shaking hand |
| [chaos.rs](crates/edit/tests/chaos.rs) | Random hands break nothing. A click changes what the preview showed. 7 to 240 frames per second give the same result |
| [play.rs](crates/app/tests/gui/play.rs) | Walking, flying, doors, the inventory and the way back to the editor |
| [anything.rs](crates/app/tests/gui/anything.rs), [trouble.rs](crates/app/tests/gui/trouble.rs) | A person who presses everything. Errors of the program, the graphics card and files |

Longer checks on 22 December 2026:

- **Preview against click.** 59,421 clicks in 2,100 random worlds did what the preview showed.
- **Drags.** 24,954 random drags changed nothing away from the path of the brush, apart from fences that joined. A hand that shook by 4 to 6 pixels at the edge of a floor put no block in a wrong row.
- **Looks.** 58 pictures of menus, tools and dialogs were drawn in 5 window sizes from 980 × 670 to 2560 × 1440, at 100, 125 and 150% scale. An agent looked at them, in the last round partly at reduced size.

## Measured

Measured on 22 December 2026 on Windows 11 with a Ryzen 9 5900X and a GeForce GTX 1080 Ti. The program was built with `cargo build --profile quick`, which is a little less optimized than a release. Times are in milliseconds. A 144 Hz screen shows a new picture every 6.9 ms.

**Full size.** [The waterfront site](trials/waterfront.strata) with 113,149 blocks, drawn at 2560 × 1440 and 125% scale with shadows, without a window on the screen. Other programs used 5 to 20% of the computer. Two runs. *Processor* is the time of the thread that runs the window.

| | Processor: median | 99% below | Longest | Graphics card: median | 99% below | Longest |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Standing still | 0.9–1.0 | 1.5–1.8 | 2.1 | 0.08 | | |
| Turning | 0.9–1.1 | 1.4–1.9 | 2.4 | 0.64 | 0.8–1.4 | 1.5 |
| Moving the preview | 1.0 | 1.4–1.7 | 1.7 | | | |
| Flying | 0.9–1.1 | 1.4–1.6 | 1.9 | 0.5 | 0.7–1.2 | 1.4 |
| Placing and breaking | 0.9 | 1.5–1.9 | 2.2 | | | |
| Play | 0.5 | 0.9 | 1.1 | 0.9 | 1.6–1.8 | 2.0 |

When other programs used 95 to 100% of the computer, the processor needed 4 to 9 ms (99%) and the graphics card at times 30 ms or more. Then you see pictures being skipped.

**Single things.**

| | Result | Where |
| --- | ---: | --- |
| Time between two pictures | median 6.93, 99% 7.61, longest 21.07. 5 of 1,370 refreshes missed | Small real window, 144 Hz, 10 seconds |
| Pictures in 3 seconds with 0, 1,000 and 8,000 mouse moves per second | 444, 441, 440 | Small real window |
| Finding the block under the pointer | median 0.003, 99% 0.006 | 9,248 and 2,048,000 blocks, the same |
| First click with the largest brush, 49 × 49 × 49 | 7.95 for the whole picture | Briarwind Mill |
| Moving Clip Y | 99% 2.3, longest 3.1 | 2,048,000 blocks |
| Fill, undo, paste or delete 100,000 blocks | at most 4.1 | Briarwind Mill |
| The same with 1,000,000 blocks | at most 7.9 | Briarwind Mill |
| Wheel | 95% of the way after 114 | By calculation |
| Changing the window size | 99% 6.4 | Small real window |
| Start until the first picture | 550 | Files already in memory |
| Doing nothing | 0 pictures, at most 0.3% of the processor | |
| Longest wait of the window while an agent worked | 23 | Waterfront |

**Where it still stops for a moment.** On a large surveyed site, Strata checks the whole edit before it is done. Filling or pasting 1,000,000 blocks there took 53 ms, letting go after a drag over 250,000 blocks 19 ms and pasting 100,000 blocks 11 ms. A single edit of many millions of blocks can stop the window for 0.3 to 1 second.

## Not checked yet

- A real window at the full 2560 × 1440, and a calm run at 155 Hz. The run there had 55 to 100% load from other programs and gave 10 to 13 ms (99%).
- A single run of 60 seconds with flying, building and Play.
- A real pen, touch screen, touchpad or remote desktop.
- Real German or French keyboards. They were tried with made-up key events only.
- Text and lines at 175 and 200% scale.
- The start of the installed release build, and the first start after switching on the computer.
- Linux.
