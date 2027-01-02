ObjC.import('CoreGraphics');
ObjC.import('ImageIO');
ObjC.import('Foundation');

function run(argv) {
	const [file, folder] = argv;
	const side = Number(argv[2]);
	const document = $.CGPDFDocumentCreateWithURL($.NSURL.fileURLWithPath(file));
	const pages = Math.min(Number($.CGPDFDocumentGetNumberOfPages(document)), Number(argv[3]));
	const colors = $.CGColorSpaceCreateDeviceRGB();
	for (let at = 1; at <= pages; at++) {
		const page = $.CGPDFDocumentGetPage(document, at);
		const box = $.CGPDFPageGetBoxRect(page, 1);
		const turned = Number($.CGPDFPageGetRotationAngle(page)) % 180 !== 0;
		const wide = turned ? box.size.height : box.size.width;
		const tall = turned ? box.size.width : box.size.height;
		const scale = side / Math.max(wide, tall);
		const width = Math.max(1, Math.round(wide * scale));
		const height = Math.max(1, Math.round(tall * scale));
		const paper = $.CGBitmapContextCreate(null, width, height, 8, 0, colors, 1);
		$.CGContextSetRGBFillColor(paper, 1, 1, 1, 1);
		$.CGContextFillRect(paper, $.CGRectMake(0, 0, width, height));
		$.CGContextScaleCTM(paper, scale, scale);
		const upright = $.CGRectMake(0, 0, wide, tall);
		$.CGContextConcatCTM(paper, $.CGPDFPageGetDrawingTransform(page, 1, upright, 0, true));
		$.CGContextDrawPDFPage(paper, page);
		const url = $.NSURL.fileURLWithPath(`${folder}/page-${at}.png`);
		const picture = $.CGImageDestinationCreateWithURL(url, $('public.png'), 1, null);
		$.CGImageDestinationAddImage(picture, $.CGBitmapContextCreateImage(paper), null);
		$.CGImageDestinationFinalize(picture);
	}
}
