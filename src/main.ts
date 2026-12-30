import { appContext } from "rapp";
import { GlanceScene } from "./GlanceScene";

export function main(argv: string[]) {
    return appContext.runScene(GlanceScene)
}
