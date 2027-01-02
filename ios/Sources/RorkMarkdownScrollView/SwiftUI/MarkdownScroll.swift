public import RorkMarkdown
public import SwiftUI
public import UIKit

/// A scroll view for SwiftUI that shows texts and views one below the other, with one selection over all
/// of them.
///
/// Use it where several texts belong together, such as the notes of a day or the steps of a guide.
/// People can select from the middle of one text to the middle of another and copy everything in
/// between, which a `List` with a `Markdown` view in each row can't offer.
///
/// ```swift
/// MarkdownScroll(opensAtEnd: true) {
///     for note in notes {
///         MarkdownScrollView.Section(id: note.id) {
///             MarkdownScrollView.Item(id: note.id, markdown: note.text)
///         }
///     }
/// }
/// ```
///
/// The texts take the font, the styles, `openURL` and everything else that a `Markdown` view takes from
/// its environment. Pass the whole text each time it grows, as for a `Markdown` view. The scroll view
/// keeps what it knows of a text under the id of its item.
///
/// Someone who reads in the middle keeps their text while items above it come, go and grow. Someone at
/// the end sees what a text there gains until they scroll up or select text.
///
/// Change the sections in `withAnimation` to open new items and close those that are gone. They move
/// with the spring of the scroll view, and not with the curve of the animation. Without `withAnimation`,
/// they are there at once. To keep an item in place during an update, such as the title of a row that
/// opens, set ``SwiftUICore/Transaction/markdownScrollAnchor``.
///
/// Each section and each item needs an id of its own. If an id comes twice, the view shows only the
/// first one and logs a warning.
///
/// The view takes all the space that it is offered and scrolls its content below bars, like a
/// `ScrollView`. `safeAreaInset(edge:alignment:spacing:content:)` puts a bar or a text field over its
/// end.
///
/// <doc:ShowingTextsWithSwiftUI> has a complete example.
public struct MarkdownScroll: View {
    private let content: ScrollContent
    private let position: Binding<ScrollPosition>?
    private let opensAtEnd: Bool
    private var taskAction: ScrollActions.TaskAction?
    private var editMenu: ScrollActions.EditMenu?

    /// Creates a scroll view.
    ///
    /// - Parameters:
    ///   - position: Where the view scrolls to. `scrollTo(edge: .bottom)` goes to the end, and the reader
    ///     then follows it. `scrollTo(id:anchor:)` puts the item at the top, and `anchor` has no effect.
    ///     The content glides there if the call is in `withAnimation`. Once the reader scrolls, the view
    ///     sets an empty position, so the same call goes there again. The default is `nil`.
    ///   - opensAtEnd: Whether the view starts at the end of its first items. The reader then follows
    ///     the end. The default is `false`.
    ///   - sections: The sections from top to bottom.
    public init(
        position: Binding<ScrollPosition>? = nil,
        opensAtEnd: Bool = false,
        @MarkdownScrollContentBuilder<MarkdownScrollView.Section>
        sections: () -> [MarkdownScrollView.Section]
    ) {
        content = ScrollContent(sections())
        self.position = position
        self.opensAtEnd = opensAtEnd
    }

    /// Runs an action when the reader taps the box of a task, such as `- [ ] Milk`.
    ///
    /// The view does not change the box itself, so change the text of the item in the action. Without an
    /// action, a box only shows whether the task is done.
    ///
    /// ```swift
    /// .taskAction { task, id in
    ///     if let index = notes.firstIndex(where: { $0.id == id as? UUID }) {
    ///         task.toggle(in: &notes[index].text)
    ///     }
    /// }
    /// ```
    ///
    /// The action takes the place of `markdownTaskAction(_:)`, which runs for the
    /// tasks of all texts without the ids of their items.
    ///
    /// - Parameter action: Runs with the task and the id of its item.
    /// - Returns: A scroll view with the action.
    public func taskAction(
        _ action: @escaping (_ task: MarkdownTask, _ itemID: AnyHashable) -> Void
    ) -> MarkdownScroll {
        var scroll = self
        scroll.taskAction = action
        return scroll
    }

    /// Sets the menu for selected text.
    ///
    /// The closure gets the selection, the ids of the selected items from top to bottom and the entries
    /// that the system suggests. A selection over several items holds the text of all of them.
    ///
    /// The system can ask for the menu more than once, and VoiceOver offers its entries as actions. So
    /// only describe the menu in the closure, and change your data in the actions of its entries.
    ///
    /// The menu takes the place of `markdownEditMenu(_:)`, whose closure does not get
    /// the ids.
    ///
    /// - Parameter menu: Returns the menu, or `nil` for the menu of the system.
    /// - Returns: A scroll view with the menu.
    public func editMenu(
        _ menu:
            @escaping (
                _ selection: MarkdownSelection, _ itemIDs: [AnyHashable],
                _ suggestedActions: [UIMenuElement]
            ) -> UIMenu?
    ) -> MarkdownScroll {
        var scroll = self
        scroll.editMenu = menu
        return scroll
    }

    /// The view with its items.
    public var body: some View {
        let surface = ScrollSurface(
            content: content,
            position: position,
            opensAtEnd: opensAtEnd,
            actions: ScrollActions(task: taskAction, menu: editMenu)
        )
        GeometryReader { geometry in
            ScrollInsets(surface: surface, insets: geometry.safeAreaInsets)
                .ignoresSafeArea()
        }
    }
}

extension Transaction {
    /// The id of an item in a ``MarkdownScroll`` that stays where the reader sees it in this update, or
    /// `nil` to keep the text at the top of the screen or the end.
    ///
    /// Set it to the id of the title when a row opens or closes. The title then stays under the finger,
    /// and the other rows move. An item off the screen has no effect.
    ///
    /// ```swift
    /// Button(step.title) {
    ///     var transaction = Transaction(animation: .default)
    ///     transaction.markdownScrollAnchor = step.id
    ///     withTransaction(transaction) { step.isOpen.toggle() }
    /// }
    /// ```
    ///
    /// Set the animation and the anchor in one transaction. In an app built with Xcode 26, a
    /// `withTransaction(_:_:_:)` inside `withAnimation(_:_:)` takes the animation away (2027-01-02).
    @Entry public var markdownScrollAnchor: AnyHashable?
}

/// The sections that one call of the app's builder made.
///
/// SwiftUI updates a view also when only its environment or its safe area changes. The sections are then
/// in the same object, and nothing has to compare them.
private final class ScrollContent {
    let sections: [MarkdownScrollView.Section]

    init(_ sections: [MarkdownScrollView.Section]) {
        self.sections = sections
    }
}

/// What the app does with tasks and selected text.
private struct ScrollActions {
    typealias TaskAction = (MarkdownTask, AnyHashable) -> Void
    typealias EditMenu = (MarkdownSelection, [AnyHashable], [UIMenuElement]) -> UIMenu?

    var task: TaskAction?
    var menu: EditMenu?
}

/// Gives the scroll view its insets in every frame in which SwiftUI moves them.
///
/// SwiftUI gives a UIKit view only the safe area of the window, without the space of a
/// `safeAreaInset(edge:alignment:spacing:content:)` and the keyboard, and it animates both itself in a
/// turn of the device. It animates only the values of a view with a body, and not those of a
/// `UIViewRepresentable` (iOS 27.2, 2027-01-01).
private struct ScrollInsets: View, Animatable {
    let surface: ScrollSurface
    var insets: EdgeInsets

    nonisolated var animatableData: EdgeInsets.AnimatableData {
        get { insets.animatableData }
        set { insets.animatableData = newValue }
    }

    var body: some View {
        var surface = surface
        surface.insets = insets
        return surface
    }
}

/// The UIKit view of a ``MarkdownScroll``.
private struct ScrollSurface: UIViewRepresentable {
    let content: ScrollContent
    let position: Binding<ScrollPosition>?
    let opensAtEnd: Bool
    let actions: ScrollActions
    var insets = EdgeInsets()

    func makeCoordinator() -> LatestUpdate {
        LatestUpdate()
    }

    func makeUIView(context: Context) -> MarkdownScrollView {
        let view = MarkdownScrollView(frame: .zero)
        view.opensAtEnd = opensAtEnd
        view.leavesOutRepeats = true
        view.contentInsetAdjustmentBehavior = .never
        view.automaticallyAdjustsScrollIndicatorInsets = false
        context.coordinator.connect(view)
        return view
    }

    func updateUIView(_ view: MarkdownScrollView, context: Context) {
        let environment = context.environment
        context.coordinator.update(view, actions: actions, position: position, in: environment)
        updateInsets(of: view, isRightToLeft: environment.layoutDirection == .rightToLeft)
        let animation = context.transaction.disablesAnimations ? nil : context.transaction.animation
        view.show(
            content.sections,
            areNew: context.coordinator.takes(content),
            in: environment,
            isAnimated: animation != nil,
            anchor: context.transaction.markdownScrollAnchor
        )
        context.coordinator.scroll(view, isAnimated: animation != nil)
    }

    private func updateInsets(of view: MarkdownScrollView, isRightToLeft: Bool) {
        let insets = UIEdgeInsets(
            top: insets.top,
            left: isRightToLeft ? insets.trailing : insets.leading,
            bottom: insets.bottom,
            right: isRightToLeft ? insets.leading : insets.trailing
        )
        if view.contentInset != insets {
            view.contentInset = insets
            view.verticalScrollIndicatorInsets = UIEdgeInsets(
                top: insets.top,
                left: -insets.left,
                bottom: insets.bottom,
                right: -insets.right
            )
        }
    }
}

/// What the latest update of a ``MarkdownScroll`` gave its scroll view, which the closures of that view use.
@MainActor
private final class LatestUpdate {
    private var content: ScrollContent?
    private var actions = ScrollActions()
    private var openURL: OpenURLAction?
    private var refresh: RefreshAction?
    private var position: Binding<ScrollPosition>?

    /// The position that the scroll view went to last, or an empty one while a newer one waits.
    private var latestPosition = ScrollPosition()

    /// How often ``latestPosition`` changed, which tells two equal ones apart.
    private var positionCount = 0

    /// Connects the scroll view to the closures of the latest update.
    func connect(_ view: MarkdownScrollView) {
        view.linkHandler = { [weak self] _, url, _ in self?.openURL?(url) }
        view.onOtherScroll = { [weak self] in self?.forgetPosition() }
    }

    /// Returns whether the content is another one than in the latest update, and keeps it.
    func takes(_ content: ScrollContent) -> Bool {
        defer { self.content = content }
        return content !== self.content
    }

    /// Takes the actions of the app and what the environment says about the view and not its items.
    func update(
        _ view: MarkdownScrollView,
        actions: ScrollActions,
        position: Binding<ScrollPosition>?,
        in environment: EnvironmentValues
    ) {
        self.position = position
        openURL = environment.openURL
        let allTasks = environment.markdownTaskAction
        let allMenus = environment.markdownEditMenu
        self.actions = ScrollActions(
            task: actions.task ?? allTasks.map { tasks in { task, _ in tasks.action(task) } },
            menu: actions.menu ?? allMenus.map { menus in { menus.provider($0, $2) } }
        )
        if (view.taskHandler != nil) != (self.actions.task != nil) {
            view.taskHandler =
                self.actions.task == nil
                ? nil : { [weak self] _, task, id in self?.actions.task?(task, id) }
        }
        if (view.editMenuProvider != nil) != (self.actions.menu != nil) {
            view.editMenuProvider =
                self.actions.menu == nil
                ? nil : { [weak self] in self?.actions.menu?($1, $2, $3) }
        }
        view.isSelectable = environment.markdownAllowsTextSelection
        let showsLinkPreviews = environment.markdownLinkPreviewBehavior == .enabled
        if view.showsLinkPreviews != showsLinkPreviews {
            view.showsLinkPreviews = showsLinkPreviews
        }
        if view.contentTransition != environment.markdownContentTransition {
            view.contentTransition = environment.markdownContentTransition
        }
        view.isScrollEnabled = environment.isScrollEnabled
        view.showsVerticalScrollIndicator =
            ![.hidden, .never].contains(environment.verticalScrollIndicatorVisibility)
        view.keyboardDismissMode = environment.scrollDismissesKeyboardMode.uiKitMode
        refresh = environment.refresh
        if (view.refreshControl != nil) != (refresh != nil) {
            view.refreshControl = refresh == nil ? nil : makeRefreshControl()
        }
    }

    /// Returns a control that shows until the newest refresh action of the app is done.
    private func makeRefreshControl() -> UIRefreshControl {
        let control = UIRefreshControl()
        let action = UIAction { [weak self, weak control] _ in
            Task {
                await self?.refresh?()
                control?.endRefreshing()
            }
        }
        control.addAction(action, for: .valueChanged)
        return control
    }

    /// Goes to the position that the app set since the latest update, as soon as the view has the item or
    /// any content at all.
    func scroll(_ view: MarkdownScrollView, isAnimated: Bool) {
        guard let position = position?.wrappedValue, position != latestPosition else {
            return
        }
        latestPosition = ScrollPosition()
        positionCount += 1
        let item = position.viewID.map { AnyHashable($0) }
        guard item.map({ view.frame(ofItem: $0) != nil }) ?? !view.order.isEmpty else {
            return
        }
        latestPosition = position
        if position.edge == .bottom {
            view.scrollToEnd(animated: isAnimated)
        } else if let item {
            view.scrollToItem(item, at: .top, animated: isAnimated)
        } else if let top = position.edge == .top ? 0 : position.point?.y ?? position.y {
            let offset = CGPoint(x: 0, y: top - view.adjustedContentInset.top)
            view.setContentOffset(offset, animated: isAnimated)
        }
    }

    /// Empties the position of the app after the reader scrolled, as soon as SwiftUI lets its state
    /// change.
    ///
    /// Until then, it stays the one that the view went to last, and an update does not go there again.
    private func forgetPosition() {
        let earlierPosition = position?.wrappedValue ?? ScrollPosition()
        guard earlierPosition != ScrollPosition() else {
            return
        }
        latestPosition = earlierPosition
        let earlierCount = positionCount
        Task {
            guard positionCount == earlierCount else {
                return
            }
            latestPosition = ScrollPosition()
            positionCount += 1
            if position?.wrappedValue == earlierPosition {
                position?.wrappedValue = ScrollPosition()
            }
        }
    }
}

extension ScrollDismissesKeyboardMode {
    /// The mode of a UIKit scroll view that does the same.
    fileprivate var uiKitMode: UIScrollView.KeyboardDismissMode {
        switch self {
        case .immediately: .onDrag
        case .interactively: .interactive
        default: .none
        }
    }
}
