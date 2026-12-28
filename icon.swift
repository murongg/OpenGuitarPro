// Render at each physical size so small Finder icons have sharp edges.
import AppKit

let root = URL(fileURLWithPath: CommandLine.arguments[1])
for size in [16,32,128,256,512] {
    for scale in [1,2] {
        let width = size*scale
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: width,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        let context = NSGraphicsContext(bitmapImageRep: bitmap)!
        NSGraphicsContext.current = context
        let factor = CGFloat(width)/1024
        context.cgContext.scaleBy(x: factor, y: factor)
        let tile = NSBezierPath(roundedRect: NSRect(x: 88, y: 88, width: 848, height: 848),
                                xRadius: 191, yRadius: 191)
        let shadow = NSShadow()
        shadow.shadowOffset = NSSize(width: 0, height: -14*factor)
        shadow.shadowBlurRadius = 24*factor
        shadow.shadowColor = .black.withAlphaComponent(0.35)
        shadow.set()
        NSColor.black.setFill()
        tile.fill()
        NSShadow().set()
        NSGradient(starting: NSColor(srgbRed: 0.07, green: 0.09, blue: 0.16, alpha: 1),
                   ending: NSColor(srgbRed: 0.19, green: 0.24, blue: 0.39, alpha: 1))!.draw(in: tile, angle: 80)
        let pick = NSBezierPath()
        pick.move(to: NSPoint(x: 214,y: 627))
        pick.curve(to: NSPoint(x: 810,y: 627), controlPoint1: NSPoint(x: 214,y: 870), controlPoint2: NSPoint(x: 810,y: 870))
        pick.curve(to: NSPoint(x: 512,y: 193), controlPoint1: NSPoint(x: 810,y: 461), controlPoint2: NSPoint(x: 606,y: 193))
        pick.curve(to: NSPoint(x: 214,y: 627), controlPoint1: NSPoint(x: 418,y: 193), controlPoint2: NSPoint(x: 214,y: 461))
        NSGradient(starting: NSColor(srgbRed: 0.10, green: 0.36, blue: 0.96, alpha: 1),
                   ending: NSColor(srgbRed: 0.28, green: 0.84, blue: 1, alpha: 1))!.draw(in: pick, angle: 70)
        NSColor.white.setFill()
        for (x,y) in [(407,421),(605,469)] {
            NSBezierPath(ovalIn: NSRect(x: x-66, y:y-47, width:132, height:100)).fill()
            NSBezierPath(rect:NSRect(x:x+17, y:y, width:56, height:196)).fill()
        }
        let beam = NSBezierPath()
        beam.move(to:NSPoint(x:424,y:595))
        for (x,y) in [(678,655),(678,725),(424,665)] {beam.line(to:NSPoint(x:x,y:y))}
        beam.close()
        beam.fill()
        NSGraphicsContext.restoreGraphicsState()
        let suffix = scale == 2 ? "@2x" : ""
        let url = root.appendingPathComponent("icon_\(size)x\(size)\(suffix).png")
        try bitmap.representation(using:.png,properties:[:])!.write(to:url)
    }
}
