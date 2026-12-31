"""Write Shotcut comparison projects beside source.mp4, without opening the media."""

from pathlib import Path
import xml.etree.ElementTree as ET


COMPARE = Path(__file__).resolve().parents[2] / "target" / "compare"
FRAMES = 600
FULL = {"in": "0", "out": str(FRAMES - 1)}  # MLT out points are inclusive.


def prop(node, name, value):
    ET.SubElement(node, "property", name=name).text = str(value)


def project(clip_frames):
    root = ET.Element("mlt", LC_NUMERIC="C", producer="main_bin")
    ET.SubElement(
        root, "profile", description="HD 1080p 30 fps",
        width="1920", height="1080", progressive="1", colorspace="709",
        frame_rate_num="30", frame_rate_den="1", sample_aspect_num="1",
        sample_aspect_den="1", display_aspect_num="16", display_aspect_den="9",
    )

    # MLT resolves the resource relative to the project. Keep the source's
    # original video and 48 kHz stereo audio, without depending on stream order.
    source = ET.SubElement(root, "chain", id="chain0", **FULL)
    prop(source, "length", FRAMES)
    prop(source, "resource", "source.mp4")
    prop(source, "mlt_service", "avformat")
    prop(source, "shotcut:caption", "source.mp4")
    library = ET.SubElement(root, "playlist", id="main_bin")
    prop(library, "shotcut:playlist", 1)
    ET.SubElement(library, "entry", producer="chain0", **FULL)

    # Shotcut reserves tractor track zero for the internal background.
    black = ET.SubElement(root, "producer", id="black", **FULL)
    prop(black, "length", FRAMES)
    prop(black, "resource", "0")
    prop(black, "mlt_service", "color")
    background = ET.SubElement(root, "playlist", id="background")
    ET.SubElement(background, "entry", producer="black", **FULL)

    video = ET.SubElement(root, "playlist", id="playlist0")
    prop(video, "shotcut:video", 1)
    prop(video, "shotcut:name", "V1")
    for start in range(0, FRAMES, clip_frames):
        ET.SubElement(video, "entry", {
            "producer": "chain0", "in": str(start), "out": str(start + clip_frames - 1),
        })

    tractor = ET.SubElement(root, "tractor", id="tractor0", **FULL)
    prop(tractor, "shotcut", 1)
    prop(tractor, "shotcut:projectAudioChannels", 2)
    # Only V1 supplies picture and sound; no mix or compositing transitions.
    ET.SubElement(tractor, "track", producer="background", hide="both")
    ET.SubElement(tractor, "track", producer="playlist0")
    ET.indent(root, space="  ")
    return ET.ElementTree(root)


if __name__ == "__main__":
    COMPARE.mkdir(parents=True, exist_ok=True)
    for filename, frames in (("timeline.mlt", 30), ("single.mlt", FRAMES)):
        path = COMPARE / filename
        project(frames).write(path, encoding="utf-8", xml_declaration=True)
        print(path)
