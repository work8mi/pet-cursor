#import <Cocoa/Cocoa.h>
#import <Carbon/Carbon.h>
#import <CoreText/CoreText.h>
#import <QuartzCore/QuartzCore.h>
#import <ApplicationServices/ApplicationServices.h>

// Rust callbacks implemented in src/mac_app.rs
extern void pet_cursor_on_tick(void);
extern void pet_cursor_on_command(int32_t cmd_id);
extern void pet_cursor_on_mouse(int32_t kind, int32_t delta);
extern void pet_cursor_on_key(int32_t kind);

// Command IDs mirrored with src/mac_app.rs
enum {
    CMD_TOGGLE_SPECIES = 1001,
    CMD_COAT_ORANGE_CAT = 1010,
    CMD_COAT_TABBY_CAT = 1011,
    CMD_COAT_HUSKY_DOG = 1012,
    CMD_COAT_CORGI_DOG = 1013,
    CMD_COAT_LAOWU_CAT = 1014,

    CMD_SIZE_SMALL = 1030,
    CMD_SIZE_MEDIUM = 1031,
    CMD_SIZE_LARGE = 1032,
    CMD_SIZE_XLARGE = 1033,

    CMD_SLEEP_AUTO = 1050,
    CMD_SLEEP_DONUT = 1051,
    CMD_SLEEP_SUPERMAN = 1052,
    CMD_SLEEP_DREAM = 1053,

    CMD_SPEAK_NOW = 1040,
    CMD_HUNT_NOW = 1047,
    CMD_TOGGLE_SOUND = 1041,
    CMD_TOGGLE_TYPING = 1046,
    CMD_TOGGLE_BONES = 1043,
    CMD_TOGGLE_PAUSE = 1044,
    CMD_TOGGLE_AUTOSTART = 1045,
    CMD_OPEN_ACCESSIBILITY = 1060,
    CMD_EXIT = 1099,
};

typedef struct {
    int32_t coat_idx;
    int32_t size_idx;
    int32_t sleep_idx;
    int32_t sound_enabled;
    int32_t typing_react;
    int32_t show_bones;
    int32_t paused;
    int32_t autostart;
    int32_t unlocked_laowu;
} MacMenuState;

typedef struct {
    int32_t w;
    int32_t h;
    int32_t origin_x;
    int32_t origin_y;
    int32_t advance_x;
} MacGlyphMetrics;

@interface PetCursorDelegate : NSObject <NSApplicationDelegate>
@property (strong) NSWindow *overlayWindow;
@property (strong) NSStatusItem *statusItem;
@property (strong) NSTimer *tickTimer;
@property (strong) id mouseMonitor;
@property (strong) id keyMonitor;
@end

static PetCursorDelegate *gDelegate = nil;
static NSSound *gActiveSound = nil;
static EventHotKeyRef gHotKeyRef = NULL;

static CGFloat primary_screen_height(void) {
    NSArray<NSScreen *> *screens = [NSScreen screens];
    if (screens.count > 0) {
        return screens[0].frame.size.height;
    }
    return 900.0;
}

static OSStatus hotkey_handler(EventHandlerCallRef nextHandler, EventRef theEvent, void *userData) {
    (void)nextHandler;
    (void)theEvent;
    (void)userData;
    pet_cursor_on_command(CMD_TOGGLE_SPECIES);
    return noErr;
}

static NSMenuItem *make_item(NSString *title, NSInteger tag, BOOL checked, id target) {
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title
                                                  action:@selector(onMenuAction:)
                                           keyEquivalent:@""];
    item.tag = tag;
    item.target = target;
    item.state = checked ? NSControlStateValueOn : NSControlStateValueOff;
    return item;
}

@implementation PetCursorDelegate

- (void)onMenuAction:(NSMenuItem *)sender {
    pet_cursor_on_command((int32_t)sender.tag);
}

- (void)onTick:(NSTimer *)timer {
    (void)timer;
    pet_cursor_on_tick();
}

- (void)installGlobalMonitors {
    NSEventMask mouseMask = NSEventMaskLeftMouseDown
                          | NSEventMaskRightMouseDown
                          | NSEventMaskOtherMouseDown
                          | NSEventMaskScrollWheel;

    self.mouseMonitor = [NSEvent addGlobalMonitorForEventsMatchingMask:mouseMask handler:^(NSEvent *event) {
        switch (event.type) {
            case NSEventTypeLeftMouseDown:
                pet_cursor_on_mouse(1, 0);
                break;
            case NSEventTypeRightMouseDown:
                pet_cursor_on_mouse(2, 0);
                break;
            case NSEventTypeOtherMouseDown:
                pet_cursor_on_mouse(3, 0);
                break;
            case NSEventTypeScrollWheel: {
                CGFloat dy = event.scrollingDeltaY;
                if (fabs(dy) > 0.2) {
                    pet_cursor_on_mouse(4, (int32_t)(dy * 10.0));
                }
                break;
            }
            default:
                break;
        }
    }];

    // Privacy-safe global key monitor: classifies ONLY physical keyCode side / Space / Enter / Delete,
    // NEVER inspects typed characters or passwords.
    self.keyMonitor = [NSEvent addGlobalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^(NSEvent *event) {
        unsigned short kc = event.keyCode;
        // Return (36), Keypad Enter (76)
        if (kc == 36 || kc == 76) {
            pet_cursor_on_key(3);
            return;
        }
        // Space (49)
        if (kc == 49) {
            pet_cursor_on_key(2);
            return;
        }
        // Delete (51), Forward Delete (117)
        if (kc == 51 || kc == 117) {
            pet_cursor_on_key(4);
            return;
        }
        // Left half of standard ANSI MacBook keyboard
        switch (kc) {
            case 0:  // A
            case 1:  // S
            case 2:  // D
            case 3:  // F
            case 5:  // G
            case 6:  // Z
            case 7:  // X
            case 8:  // C
            case 9:  // V
            case 11: // B
            case 12: // Q
            case 13: // W
            case 14: // E
            case 15: // R
            case 17: // T
            case 18: // 1
            case 19: // 2
            case 20: // 3
            case 21: // 4
            case 23: // 5
            case 48: // Tab
                pet_cursor_on_key(0); // LeftHand
                break;
            default:
                pet_cursor_on_key(1); // RightHand
                break;
        }
    }];
}

- (void)installGlobalHotKey {
    EventTypeSpec eventType;
    eventType.eventClass = kEventClassKeyboard;
    eventType.eventKind = kEventHotKeyPressed;
    InstallApplicationEventHandler(&hotkey_handler, 1, &eventType, NULL, NULL);

    EventHotKeyID hotKeyID;
    hotKeyID.signature = 'PETC';
    hotKeyID.id = 1;
    // Control + Option + P (matches Ctrl+Alt+P on Windows!)
    RegisterEventHotKey(kVK_ANSI_P, controlKey | optionKey, hotKeyID, GetApplicationEventTarget(), 0, &gHotKeyRef);
}

@end

float mac_get_backing_scale(void) {
    NSScreen *scr = [NSScreen mainScreen];
    if (!scr) {
        NSArray<NSScreen *> *all = [NSScreen screens];
        scr = all.count > 0 ? all[0] : nil;
    }
    CGFloat s = scr ? scr.backingScaleFactor : 2.0;
    return (float)(s > 0.5 ? s : 2.0);
}

void mac_get_cursor_pos(float *out_x, float *out_y) {
    NSPoint pt = [NSEvent mouseLocation];
    CGFloat h = primary_screen_height();
    *out_x = (float)pt.x;
    *out_y = (float)(h - pt.y);
}

void mac_init_app(int32_t logical_size) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];

        gDelegate = [[PetCursorDelegate alloc] init];
        app.delegate = gDelegate;

        NSRect frame = NSMakeRect(200, 200, logical_size, logical_size);
        NSWindow *win = [[NSWindow alloc] initWithContentRect:frame
                                                    styleMask:NSWindowStyleMaskBorderless
                                                      backing:NSBackingStoreBuffered
                                                        defer:NO];
        win.opaque = NO;
        win.backgroundColor = [NSColor clearColor];
        win.hasShadow = NO;
        win.ignoresMouseEvents = YES;
        win.level = NSStatusWindowLevel;
        win.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces
                               | NSWindowCollectionBehaviorFullScreenAuxiliary
                               | NSWindowCollectionBehaviorStationary
                               | NSWindowCollectionBehaviorIgnoresCycle;

        NSView *content = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, logical_size, logical_size)];
        content.wantsLayer = YES;
        content.layer.backgroundColor = [NSColor clearColor].CGColor;
        win.contentView = content;
        [win orderFrontRegardless];
        gDelegate.overlayWindow = win;

        gDelegate.statusItem = [[NSStatusBar systemStatusBar] statusItemWithLength:NSVariableStatusItemLength];
        [gDelegate installGlobalMonitors];
        [gDelegate installGlobalHotKey];

        // Request Accessibility/Input Monitoring politely once if not yet trusted
        NSDictionary *opts = @{(__bridge id)kAXTrustedCheckOptionPrompt: @YES};
        AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)opts);

        gDelegate.tickTimer = [NSTimer scheduledTimerWithTimeInterval:(1.0 / 60.0)
                                                               target:gDelegate
                                                             selector:@selector(onTick:)
                                                             userInfo:nil
                                                              repeats:YES];
        [[NSRunLoop mainRunLoop] addTimer:gDelegate.tickTimer forMode:NSRunLoopCommonModes];
    }
}

void mac_run_loop(void) {
    @autoreleasepool {
        [[NSApplication sharedApplication] run];
    }
}

void mac_quit_app(void) {
    @autoreleasepool {
        if (gHotKeyRef) {
            UnregisterEventHotKey(gHotKeyRef);
            gHotKeyRef = NULL;
        }
        [[NSApplication sharedApplication] terminate:nil];
    }
}

void mac_set_overlay_visible(int32_t visible) {
    @autoreleasepool {
        if (!gDelegate || !gDelegate.overlayWindow) return;
        if (visible) {
            [gDelegate.overlayWindow orderFrontRegardless];
        } else {
            [gDelegate.overlayWindow orderOut:nil];
        }
    }
}

void mac_open_accessibility_settings(void) {
    @autoreleasepool {
        NSURL *url = [NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"];
        [[NSWorkspace sharedWorkspace] openURL:url];
    }
}

void mac_update_overlay(const uint8_t *rgba, int32_t px_w, int32_t px_h, float win_x, float win_y, float logical_w, float logical_h, float backing_scale) {
    @autoreleasepool {
        if (!gDelegate || !gDelegate.overlayWindow || !rgba) return;

        CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
        CFDataRef data = CFDataCreate(kCFAllocatorDefault, rgba, (CFIndex)(px_w * px_h * 4));
        CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
        CGImageRef img = CGImageCreate(
            (size_t)px_w,
            (size_t)px_h,
            8,
            32,
            (size_t)(px_w * 4),
            cs,
            (CGBitmapInfo)(kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big),
            provider,
            NULL,
            false,
            kCGRenderingIntentDefault
        );

        CALayer *layer = gDelegate.overlayWindow.contentView.layer;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        layer.contentsScale = (CGFloat)backing_scale;
        layer.contents = (__bridge id)img;
        [CATransaction commit];

        CGFloat h = primary_screen_height();
        CGFloat cocoa_y = h - (CGFloat)win_y - (CGFloat)logical_h;
        [gDelegate.overlayWindow setFrame:NSMakeRect((CGFloat)win_x, cocoa_y, (CGFloat)logical_w, (CGFloat)logical_h) display:NO];

        if (img) CGImageRelease(img);
        if (provider) CGDataProviderRelease(provider);
        if (data) CFRelease(data);
        if (cs) CGColorSpaceRelease(cs);
    }
}

void mac_update_tray_icon(const uint8_t *rgba, int32_t px_w, int32_t px_h, const char *tooltip_utf8) {
    @autoreleasepool {
        if (!gDelegate || !gDelegate.statusItem || !rgba) return;

        CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
        CFDataRef data = CFDataCreate(kCFAllocatorDefault, rgba, (CFIndex)(px_w * px_h * 4));
        CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
        CGImageRef cgImg = CGImageCreate(
            (size_t)px_w,
            (size_t)px_h,
            8,
            32,
            (size_t)(px_w * 4),
            cs,
            (CGBitmapInfo)(kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big),
            provider,
            NULL,
            true,
            kCGRenderingIntentDefault
        );

        if (cgImg) {
            NSImage *img = [[NSImage alloc] initWithCGImage:cgImg size:NSMakeSize(22, 22)];
            img.template = NO;
            gDelegate.statusItem.button.image = img;
            if (tooltip_utf8) {
                gDelegate.statusItem.button.toolTip = [NSString stringWithUTF8String:tooltip_utf8];
            }
            CGImageRelease(cgImg);
        }
        if (provider) CGDataProviderRelease(provider);
        if (data) CFRelease(data);
        if (cs) CGColorSpaceRelease(cs);
    }
}

void mac_rebuild_menu(const MacMenuState *st) {
    @autoreleasepool {
        if (!gDelegate || !gDelegate.statusItem || !st) return;

        NSMenu *menu = [[NSMenu alloc] initWithTitle:@"Pet Cursor"];
        [menu addItem:make_item(@"切换 猫 / 狗  (⌃⌥P)", CMD_TOGGLE_SPECIES, NO, gDelegate)];
        [menu addItem:make_item(@"打个招呼 (喵 / 汪)", CMD_SPEAK_NOW, NO, gDelegate)];
        [menu addItem:make_item(@"演示捕猎动作 (中键亦可触发)", CMD_HUNT_NOW, NO, gDelegate)];
        [menu addItem:[NSMenuItem separatorItem]];

        // 宠物外观子菜单
        NSMenuItem *coatRoot = [[NSMenuItem alloc] initWithTitle:@"宠物外观 (v2 主题)" action:nil keyEquivalent:@""];
        NSMenu *coatSub = [[NSMenu alloc] initWithTitle:@"宠物外观"];
        [coatSub addItem:make_item(@"橘猫 (Orange Cat)", CMD_COAT_ORANGE_CAT, st->coat_idx == 0, gDelegate)];
        [coatSub addItem:make_item(@"狸花猫 (Li Hua Cat)", CMD_COAT_TABBY_CAT, st->coat_idx == 1, gDelegate)];
        [coatSub addItem:[NSMenuItem separatorItem]];
        [coatSub addItem:make_item(@"哈士奇 (Husky)", CMD_COAT_HUSKY_DOG, st->coat_idx == 2, gDelegate)];
        [coatSub addItem:make_item(@"柯基 (Corgi)", CMD_COAT_CORGI_DOG, st->coat_idx == 3, gDelegate)];
        [coatSub addItem:[NSMenuItem separatorItem]];
        if (st->unlocked_laowu || st->coat_idx == 4) {
            [coatSub addItem:make_item(@"★ 彩蛋：老吴猫 (已解锁)", CMD_COAT_LAOWU_CAT, st->coat_idx == 4, gDelegate)];
        } else {
            NSMenuItem *locked = [[NSMenuItem alloc] initWithTitle:@"? 隐藏彩蛋 (切换猫狗概率触发)" action:nil keyEquivalent:@""];
            locked.enabled = NO;
            [coatSub addItem:locked];
        }
        coatRoot.submenu = coatSub;
        [menu addItem:coatRoot];

        // 宠物大小子菜单
        NSMenuItem *szRoot = [[NSMenuItem alloc] initWithTitle:@"宠物大小" action:nil keyEquivalent:@""];
        NSMenu *szSub = [[NSMenu alloc] initWithTitle:@"宠物大小"];
        [szSub addItem:make_item(@"小号", CMD_SIZE_SMALL, st->size_idx == 0, gDelegate)];
        [szSub addItem:make_item(@"中号 (默认)", CMD_SIZE_MEDIUM, st->size_idx == 1, gDelegate)];
        [szSub addItem:make_item(@"大号", CMD_SIZE_LARGE, st->size_idx == 2, gDelegate)];
        [szSub addItem:make_item(@"超大号", CMD_SIZE_XLARGE, st->size_idx == 3, gDelegate)];
        szRoot.submenu = szSub;
        [menu addItem:szRoot];

        // 睡觉姿势子菜单
        NSMenuItem *slpRoot = [[NSMenuItem alloc] initWithTitle:@"睡觉姿势 (3版)" action:nil keyEquivalent:@""];
        NSMenu *slpSub = [[NSMenu alloc] initWithTitle:@"睡觉姿势"];
        [slpSub addItem:make_item(@"随机轮换 3 种睡姿 (默认)", CMD_SLEEP_AUTO, st->sleep_idx == 0, gDelegate)];
        [slpSub addItem:[NSMenuItem separatorItem]];
        [slpSub addItem:make_item(@"1. 甜甜圈蜷缩睡 (立刻预览)", CMD_SLEEP_DONUT, st->sleep_idx == 1, gDelegate)];
        [slpSub addItem:make_item(@"2. 超人式大字趴睡 (立刻预览)", CMD_SLEEP_SUPERMAN, st->sleep_idx == 2, gDelegate)];
        [slpSub addItem:make_item(@"3. 侧躺浅睡甩尾 / 做梦抽搐 (立刻预览)", CMD_SLEEP_DREAM, st->sleep_idx == 3, gDelegate)];
        slpRoot.submenu = slpSub;
        [menu addItem:slpRoot];

        [menu addItem:[NSMenuItem separatorItem]];
        [menu addItem:make_item(@"开启叫声音效", CMD_TOGGLE_SOUND, st->sound_enabled != 0, gDelegate)];
        [menu addItem:make_item(@"打字互动动作 (灵动敲键)", CMD_TOGGLE_TYPING, st->typing_react != 0, gDelegate)];
        [menu addItem:make_item(@"显示骨骼连线 (Show bones)", CMD_TOGGLE_BONES, st->show_bones != 0, gDelegate)];
        [menu addItem:make_item(@"暂时隐藏宠物", CMD_TOGGLE_PAUSE, st->paused != 0, gDelegate)];
        [menu addItem:make_item(@"开机自动启动", CMD_TOGGLE_AUTOSTART, st->autostart != 0, gDelegate)];
        [menu addItem:make_item(@"打开辅助功能权限设置...", CMD_OPEN_ACCESSIBILITY, NO, gDelegate)];
        [menu addItem:[NSMenuItem separatorItem]];
        [menu addItem:make_item(@"退出 Pet Cursor", CMD_EXIT, NO, gDelegate)];

        gDelegate.statusItem.menu = menu;
    }
}

void mac_play_wav_bytes(const uint8_t *bytes, size_t len) {
    @autoreleasepool {
        if (!bytes || len == 0) return;
        NSData *data = [NSData dataWithBytes:bytes length:len];
        NSSound *snd = [[NSSound alloc] initWithData:data];
        if (snd) {
            gActiveSound = snd;
            [snd play];
        }
    }
}

/// Rasterizes a single Unicode/Chinese glyph using macOS PingFangSC-Semibold via CoreText.
/// Writes up to `buf_cap` 8-bit alpha bytes into `out_buf`. Returns 1 on success, 0 on empty/fallback.
int32_t mac_rasterize_glyph(
    uint32_t codepoint,
    int32_t px_height,
    MacGlyphMetrics *out_metrics,
    uint8_t *out_buf,
    int32_t buf_cap
) {
    @autoreleasepool {
        if (!out_metrics || px_height <= 0) return 0;

        UniChar chars[2];
        CFIndex charCount = 0;
        if (codepoint <= 0xFFFF) {
            chars[0] = (UniChar)codepoint;
            charCount = 1;
        } else {
            uint32_t v = codepoint - 0x10000;
            chars[0] = (UniChar)(0xD800 + (v >> 10));
            chars[1] = (UniChar)(0xDC00 + (v & 0x3FF));
            charCount = 2;
        }

        CTFontRef baseFont = CTFontCreateWithName(CFSTR("PingFangSC-Semibold"), (CGFloat)px_height, NULL);
        if (!baseFont) {
            baseFont = CTFontCreateUIFontForLanguage(kCTFontUIFontSystem, (CGFloat)px_height, NULL);
        }
        CFStringRef str = CFStringCreateWithCharacters(kCFAllocatorDefault, chars, charCount);
        CTFontRef font = CTFontCreateForString(baseFont, str, CFRangeMake(0, charCount));
        CFRelease(str);
        if (baseFont) CFRelease(baseFont);
        if (!font) return 0;

        CGGlyph glyphs[2] = {0, 0};
        bool found = CTFontGetGlyphsForCharacters(font, chars, glyphs, charCount);
        if (!found) {
            CFRelease(font);
            return 0;
        }

        CGGlyph g = glyphs[0];
        CGSize adv = CGSizeZero;
        CTFontGetAdvancesForGlyphs(font, kCTFontOrientationHorizontal, &g, &adv, 1);
        CGRect bbox = CTFontGetBoundingRectsForGlyphs(font, kCTFontOrientationHorizontal, &g, NULL, 1);

        int32_t w = (int32_t)ceil(bbox.size.width) + 2;
        int32_t h = (int32_t)ceil(bbox.size.height) + 2;
        if (w <= 2 || h <= 2 || w * h > buf_cap) {
            out_metrics->w = 0;
            out_metrics->h = 0;
            out_metrics->origin_x = 0;
            out_metrics->origin_y = 0;
            out_metrics->advance_x = (int32_t)lround(adv.width);
            CFRelease(font);
            return 1;
        }

        memset(out_buf, 0, (size_t)(w * h));
        CGContextRef ctx = CGBitmapContextCreate(
            out_buf,
            (size_t)w,
            (size_t)h,
            8,
            (size_t)w,
            NULL, // MUST be NULL for kCGImageAlphaOnly
            (CGBitmapInfo)kCGImageAlphaOnly
        );
        if (!ctx) {
            CFRelease(font);
            return 0;
        }

        CGContextSetAllowsAntialiasing(ctx, true);
        CGContextSetShouldAntialias(ctx, true);

        CGFloat draw_x = -floor(bbox.origin.x) + 1.0;
        CGFloat draw_y = -floor(bbox.origin.y) + 1.0;
        CGPoint pos = CGPointMake(draw_x, draw_y);
        CTFontDrawGlyphs(font, &g, &pos, 1, ctx);

        CGContextRelease(ctx);
        CFRelease(font);

        out_metrics->w = w;
        out_metrics->h = h;
        out_metrics->origin_x = (int32_t)floor(bbox.origin.x) - 1;
        out_metrics->origin_y = (int32_t)ceil(bbox.origin.y + bbox.size.height) + 1;
        out_metrics->advance_x = (int32_t)lround(adv.width);
        return 1;
    }
}
