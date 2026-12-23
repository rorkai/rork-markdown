import Darwin
import UIKit

/// The classes of the SafariServices framework that the menu of a link uses.
///
/// UIKit loads the framework when a menu first needs it, and so does this type. Linking it would
/// make every app load about 440 more frameworks when it starts, which takes close to a second on
/// a simulator (iOS 27.2, 2026-12-23).
@MainActor
enum SafariServicesLoader {
    /// Returns a view controller that loads and shows a web page.
    ///
    /// - Parameter url: The address, whose scheme is `http` or `https`. The framework raises an
    ///   exception for any other one.
    /// - Returns: The view controller, or `nil` if the framework has no class for it.
    static func makeViewController(for url: URL) -> UIViewController? {
        guard let type = loadedClass("SFSafariViewController") else {
            return nil
        }
        class_addProtocol(type, (any WebPageController).self)
        return (type as? any WebPageController.Type)?.init(url: url) as? UIViewController
    }

    /// Returns the reader's Reading List, or `nil` if the device does not let apps add to it.
    static func readingList() -> (any ReadingList)? {
        guard let type = loadedClass("SSReadingList") else {
            return nil
        }
        class_addProtocol(type, (any ReadingList).self)
        return (type as? any ReadingList.Type)?.defaultList()
    }

    private static func loadedClass(_ name: String) -> AnyClass? {
        dlopen("/System/Library/Frameworks/SafariServices.framework/SafariServices", RTLD_LAZY)
        return NSClassFromString(name)
    }
}

/// The part of `SFSafariViewController` that the menu of a link uses.
@MainActor
@objc private protocol WebPageController {
    @objc(initWithURL:)
    init(url: URL)
}

/// The part of `SSReadingList` that the menu of a link uses.
@MainActor
@objc protocol ReadingList {
    @objc(defaultReadingList)
    static func defaultList() -> (any ReadingList)?

    /// Adds a web page, after the system asks the reader.
    @objc(addReadingListItemWithURL:title:previewText:error:)
    func addItem(with url: URL, title: String?, previewText: String?) throws
}
