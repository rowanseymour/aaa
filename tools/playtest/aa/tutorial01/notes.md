# Playing tutorial01

- At ~20 s the tutorial asks you to move the pointer to the screen's left edge and waits there; `key left` pans the camera and satisfies it, after which the regiment is handed to you and the MOVE step starts.
- When a step starts, the tutorial pans the camera to its target (compass, Corps HQ, then the Germans); orders on things still off screen fail with out_of_view, so `wait` a few seconds until `camera.panning` is false before ordering.
- Objective 6 (attach): select the damaged regiment 3868 and press `action.hq-attach` with no target; it joins the nearby Infantry Division HQ at once.
